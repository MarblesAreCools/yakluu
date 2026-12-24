//! Encrypted SQLite (SQLCipher) store.
//!
//! Rows keep a few index columns plus the full record as JSON, so the schema
//! stays small while the types evolve.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::{Mutex, MutexGuard, PoisonError};

use parking_lot::{ReentrantMutex, ReentrantMutexGuard};
use rusqlite::{params, Connection, OptionalExtension};

use crate::apply::RETAIN;
use crate::emoji::{hash_of, EmojiHash, EmojiRef};
use crate::model::{
    AttId, AttState, CallLine, Contact, Device, Event, GifKind, Key, Message, MsgId, Profile,
    SavedGif,
};

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum StoreError {
    #[error("Your message database couldn't be unlocked.")]
    WrongKey,
    #[error("Database error: {0}")]
    Io(String),
}

pub(crate) fn io<E: std::fmt::Display>(e: E) -> StoreError {
    StoreError::Io(e.to_string())
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS contacts (key BLOB PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS messages (
    id BLOB PRIMARY KEY, contact BLOB NOT NULL, ts INTEGER NOT NULL,
    pinned INTEGER NOT NULL, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS messages_by_contact ON messages(contact, ts, id);
CREATE TABLE IF NOT EXISTS outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT, contact BLOB NOT NULL,
    event_id BLOB NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS profile (id INTEGER PRIMARY KEY CHECK (id = 1), json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS tombstones (id BLOB PRIMARY KEY);
";

/// Version 2 (phones): paired devices, small settings, unread counts. Only adds tables.
const SCHEMA_V2: &str = "
CREATE TABLE IF NOT EXISTS devices (
    key BLOB PRIMARY KEY, name TEXT NOT NULL, added_at INTEGER NOT NULL, push TEXT);
CREATE TABLE IF NOT EXISTS settings (name TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS unread (contact BLOB PRIMARY KEY, count INTEGER NOT NULL);
PRAGMA user_version = 2;
";

/// Version 3 (media): where each attachment's bytes are. Rows go with their message.
const SCHEMA_V3: &str = "
CREATE TABLE IF NOT EXISTS attachments (
    id BLOB PRIMARY KEY, msg BLOB NOT NULL, contact BLOB NOT NULL,
    ts INTEGER NOT NULL, state TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS attachments_by_msg ON attachments(msg);
CREATE TRIGGER IF NOT EXISTS attachments_follow_messages AFTER DELETE ON messages
    BEGIN DELETE FROM attachments WHERE msg = old.id; END;
PRAGMA user_version = 3;
";

/// Version 4 (calls): call lines, local to this computer.
const SCHEMA_V4: &str = "
CREATE TABLE IF NOT EXISTS call_lines (
    id BLOB PRIMARY KEY, contact BLOB NOT NULL, ts INTEGER NOT NULL,
    kind TEXT NOT NULL, secs INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS call_lines_by_contact ON call_lines(contact, ts);
PRAGMA user_version = 4;
";

/// Version 5 (GIFs): favorite and uploaded GIFs, local to this computer.
const SCHEMA_V5: &str = "
CREATE TABLE IF NOT EXISTS saved_gifs (
    id BLOB PRIMARY KEY, kind TEXT NOT NULL, hash BLOB NOT NULL,
    added INTEGER NOT NULL, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS saved_gifs_by_kind ON saved_gifs(kind, added);
PRAGMA user_version = 5;
";

/// Version 6 (custom emoji): each person's list (`owner` is a contact's key, or
/// empty for mine), and the pictures by hash.
const SCHEMA_V6: &str = "
CREATE TABLE IF NOT EXISTS emojis (
    owner BLOB NOT NULL, name TEXT NOT NULL, hash BLOB NOT NULL,
    PRIMARY KEY (owner, name));
CREATE TABLE IF NOT EXISTS emoji_images (
    hash BLOB PRIMARY KEY, data BLOB NOT NULL, added INTEGER NOT NULL);
PRAGMA user_version = 6;
";
/// Version 9: messages with files in them are marked, so they're kept and found.
/// Every open sets an earlier version first, so look for the column, not the number.
fn schema_v9(db: &Connection) -> rusqlite::Result<()> {
    let has = "SELECT count(*) FROM pragma_table_info('messages') WHERE name = 'files'";
    if db.query_row(has, [], |r| r.get::<_, i64>(0))? == 0 {
        db.execute_batch(
            "BEGIN;
             ALTER TABLE messages ADD COLUMN files INTEGER NOT NULL DEFAULT 0;
             UPDATE messages SET files = 1 WHERE EXISTS (
                 SELECT 1 FROM json_each(messages.json, '$.attachments')
                 WHERE json_extract(value, '$.mime') <> 'image/gif');
             COMMIT;",
        )?;
    }
    db.execute_batch(
        "CREATE INDEX IF NOT EXISTS messages_with_files ON messages(contact, ts, id)
             WHERE files = 1;
         CREATE INDEX IF NOT EXISTS messages_that_count ON messages(contact, ts, id)
             WHERE pinned = 0 AND files = 0;
         PRAGMA user_version = 9;",
    )
}
/// `emojis.owner` for my own.
const MINE: &[u8] = &[];

/// Call lines kept per contact.
pub const CALL_LINES_KEPT: usize = 500;

pub struct Store {
    db: Mutex<Connection>,
    /// Held for the length of `atomically`, and by everyone else while they use `db`:
    /// what another thread writes would be undone with it. True inside `atomically`.
    tx: ReentrantMutex<Cell<bool>>,
    pub(crate) vault_rev: AtomicU64,
    pub(crate) rooms: Mutex<crate::room::Rooms>,
    /// Notes about fast games, to go out now or never.
    pub(crate) plays: Mutex<HashMap<Key, VecDeque<(MsgId, String)>>>,
    pub(crate) identity: std::sync::OnceLock<iroh::SecretKey>,
}

pub(crate) struct Db<'a> {
    // Let go of first.
    db: MutexGuard<'a, Connection>,
    _tx: ReentrantMutexGuard<'a, Cell<bool>>,
}

/// A transaction under way. Unless it was committed it's undone, also after a panic:
/// left open, everything saved later would be part of it, and lost with it.
struct Change<'a> {
    store: &'a Store,
    inside: &'a Cell<bool>,
    open: bool,
}

impl Drop for Change<'_> {
    fn drop(&mut self) {
        if self.open {
            // It may be over already, after some errors.
            let _ = self.store.db().execute_batch("ROLLBACK");
        }
        self.inside.set(false);
    }
}

impl std::ops::Deref for Db<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        &self.db
    }
}

impl Store {
    pub fn open(path: &Path, key: &[u8; 32]) -> Result<Store, StoreError> {
        Self::init(Connection::open(path).map_err(io)?, key)
    }

    pub fn open_in_memory(key: &[u8; 32]) -> Result<Store, StoreError> {
        Self::init(Connection::open_in_memory().map_err(io)?, key)
    }

    fn init(db: Connection, key: &[u8; 32]) -> Result<Store, StoreError> {
        db.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(key)))
            .map_err(io)?;
        // Reading the schema fails if the key is wrong; nothing has been written yet.
        db.query_row("SELECT count(*) FROM sqlite_master", [], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(|e| match e.sqlite_error_code() {
            // Only "not a database" means the key is wrong; "busy" and the like are other problems.
            Some(rusqlite::ErrorCode::NotADatabase) => StoreError::WrongKey,
            _ => io(e),
        })?;
        db.execute_batch(SCHEMA).map_err(io)?;
        db.execute_batch(SCHEMA_V2).map_err(io)?;
        db.execute_batch(SCHEMA_V3).map_err(io)?;
        db.execute_batch(SCHEMA_V4).map_err(io)?;
        db.execute_batch(SCHEMA_V5).map_err(io)?;
        db.execute_batch(SCHEMA_V6).map_err(io)?;
        db.execute_batch(crate::vault::SCHEMA_V7).map_err(io)?;
        db.execute_batch(crate::group::SCHEMA_V8).map_err(io)?;
        schema_v9(&db).map_err(io)?;
        db.execute_batch(crate::live::SCHEMA_V10).map_err(io)?;
        db.execute_batch(crate::game::SCHEMA_V11).map_err(io)?;
        Ok(Store {
            db: Mutex::new(db),
            tx: ReentrantMutex::new(Cell::new(false)),
            vault_rev: AtomicU64::new(0),
            rooms: Default::default(),
            plays: Default::default(),
            identity: std::sync::OnceLock::new(),
        })
    }

    pub(crate) fn db(&self) -> Db<'_> {
        let tx = self.tx.lock();
        Db {
            // After a panic it's as good as before: `Change` undoes what was half done.
            db: self.db.lock().unwrap_or_else(PoisonError::into_inner),
            _tx: tx,
        }
    }

    pub fn add_contact(&self, c: &Contact) -> Result<(), StoreError> {
        let json = serde_json::to_string(c).map_err(io)?;
        self.db()
            .execute(
                "INSERT INTO contacts (key, json) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET json = excluded.json",
                params![&c.key[..], json],
            )
            .map_err(io)?;
        Ok(())
    }

    pub fn contacts(&self) -> Result<Vec<Contact>, StoreError> {
        let db = self.db();
        let mut st = db
            .prepare("SELECT json FROM contacts ORDER BY rowid")
            .map_err(io)?;
        let rows = st.query_map([], |r| r.get::<_, String>(0)).map_err(io)?;
        rows.map(|j| serde_json::from_str(&j.map_err(io)?).map_err(io))
            .collect()
    }

    pub fn contact(&self, key: &Key) -> Result<Option<Contact>, StoreError> {
        let j: Option<String> = self
            .db()
            .query_row(
                "SELECT json FROM contacts WHERE key = ?1",
                [&key[..]],
                |r| r.get(0),
            )
            .optional()
            .map_err(io)?;
        j.map(|j| serde_json::from_str(&j).map_err(io)).transpose()
    }

    pub fn set_contact_profile(
        &self,
        key: &Key,
        name: Option<String>,
        avatar: Option<Vec<u8>>,
    ) -> Result<(), StoreError> {
        if let Some(mut c) = self.contact(key)? {
            c.name = name;
            c.avatar = avatar;
            self.add_contact(&c)?;
        }
        Ok(())
    }

    pub fn remove_contact(&self, key: &Key) -> Result<(), StoreError> {
        let db = self.db();
        db.execute("DELETE FROM contacts WHERE key = ?1", [&key[..]])
            .map_err(io)?;
        db.execute("DELETE FROM messages WHERE contact = ?1", [&key[..]])
            .map_err(io)?;
        db.execute("DELETE FROM outbox WHERE contact = ?1", [&key[..]])
            .map_err(io)?;
        db.execute("DELETE FROM call_lines WHERE contact = ?1", [&key[..]])
            .map_err(io)?;
        db.execute("DELETE FROM emojis WHERE owner = ?1", [&key[..]])
            .map_err(io)?;
        db.execute("DELETE FROM vault WHERE contact = ?1", [&key[..]])
            .map_err(io)?;
        db.execute(
            "DELETE FROM live_files WHERE live IN (SELECT id FROM live WHERE contact = ?1)",
            [&key[..]],
        )
        .map_err(io)?;
        db.execute("DELETE FROM live WHERE contact = ?1", [&key[..]])
            .map_err(io)?;
        Ok(())
    }

    /// Deletes a chat's messages, pins included, and its unread count.
    pub(crate) fn drop_chat(&self, chat: &Key) -> Result<(), StoreError> {
        let db = self.db();
        db.execute("DELETE FROM messages WHERE contact = ?1", [&chat[..]])
            .map_err(io)?;
        db.execute("DELETE FROM unread WHERE contact = ?1", [&chat[..]])
            .map_err(io)?;
        Ok(())
    }

    fn emojis_of(&self, owner: &[u8]) -> Result<Vec<EmojiRef>, StoreError> {
        let db = self.db();
        let mut q = db
            .prepare("SELECT name, hash FROM emojis WHERE owner = ?1 ORDER BY name")
            .map_err(io)?;
        let rows = q
            .query_map([owner], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(io)?;
        rows.map(|r| r.map(|(name, hash)| EmojiRef { name, hash }).map_err(io))
            .collect()
    }

    /// My custom emoji, by name.
    pub fn my_emojis(&self) -> Result<Vec<EmojiRef>, StoreError> {
        self.emojis_of(MINE)
    }

    /// A contact's custom emoji, by name (some pictures may still be on their way).
    pub fn contact_emojis(&self, contact: &Key) -> Result<Vec<EmojiRef>, StoreError> {
        self.emojis_of(contact)
    }

    /// Adds one of mine. False if I already have one of that name.
    pub fn add_my_emoji(&self, name: &str, data: &[u8], now: i64) -> Result<bool, StoreError> {
        let hash = hash_of(data);
        self.atomically(|| {
            self.save_emoji_image(&hash, data, now)?;
            let n = self
                .db()
                .execute(
                    "INSERT OR IGNORE INTO emojis (owner, name, hash) VALUES (?1, ?2, ?3)",
                    params![MINE, name, hash],
                )
                .map_err(io)?;
            Ok(n == 1)
        })
    }

    /// Renames one of mine. False if there's no such emoji or the new name is taken.
    pub fn rename_my_emoji(&self, name: &str, to: &str) -> Result<bool, StoreError> {
        let n = self
            .db()
            .execute(
                "UPDATE OR IGNORE emojis SET name = ?3 WHERE owner = ?1 AND name = ?2",
                params![MINE, name, to],
            )
            .map_err(io)?;
        Ok(n == 1)
    }

    /// Takes one of mine off the list. Its picture stays while messages use it.
    pub fn remove_my_emoji(&self, name: &str) -> Result<(), StoreError> {
        self.db()
            .execute(
                "DELETE FROM emojis WHERE owner = ?1 AND name = ?2",
                params![MINE, name],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Replaces a contact's list with the one they sent.
    pub fn set_contact_emojis(&self, contact: &Key, list: &[EmojiRef]) -> Result<(), StoreError> {
        self.atomically(|| {
            let db = self.db();
            db.execute("DELETE FROM emojis WHERE owner = ?1", [&contact[..]])
                .map_err(io)?;
            for e in list {
                db.execute(
                    "INSERT INTO emojis (owner, name, hash) VALUES (?1, ?2, ?3)",
                    params![&contact[..], e.name, e.hash],
                )
                .map_err(io)?;
            }
            Ok(())
        })
    }

    pub fn emoji_image(&self, hash: &EmojiHash) -> Result<Option<Vec<u8>>, StoreError> {
        self.db()
            .query_row(
                "SELECT data FROM emoji_images WHERE hash = ?1",
                [hash],
                |r| r.get(0),
            )
            .optional()
            .map_err(io)
    }

    pub fn save_emoji_image(
        &self,
        hash: &EmojiHash,
        data: &[u8],
        now: i64,
    ) -> Result<(), StoreError> {
        self.db()
            .execute(
                "INSERT INTO emoji_images (hash, data, added) VALUES (?1, ?2, ?3)
                 ON CONFLICT(hash) DO UPDATE SET added = excluded.added",
                params![hash, data, now],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Pictures on a contact's list that aren't here yet.
    pub fn missing_emoji_images(&self, contact: &Key) -> Result<Vec<EmojiHash>, StoreError> {
        let db = self.db();
        let mut q = db
            .prepare(
                "SELECT DISTINCT hash FROM emojis WHERE owner = ?1
                 AND hash NOT IN (SELECT hash FROM emoji_images) ORDER BY name",
            )
            .map_err(io)?;
        let rows = q.query_map([&contact[..]], |r| r.get(0)).map_err(io)?;
        rows.map(|r| r.map_err(io)).collect()
    }

    /// Deletes pictures saved before `before` that no list and no message uses.
    pub fn sweep_emoji_images(&self, before: i64) -> Result<usize, StoreError> {
        self.atomically(|| {
            let db = self.db();
            let old: Vec<EmojiHash> = db
                .prepare(
                    "SELECT hash FROM emoji_images WHERE added < ?1
                     AND hash NOT IN (SELECT hash FROM emojis)",
                )
                .map_err(io)?
                .query_map([before], |r| r.get(0))
                .map_err(io)?
                .collect::<Result<_, _>>()
                .map_err(io)?;
            if old.is_empty() {
                return Ok(0);
            }
            let mut used: HashSet<EmojiHash> = HashSet::new();
            let mut q = db.prepare("SELECT json FROM messages").map_err(io)?;
            for j in q.query_map([], |r| r.get::<_, String>(0)).map_err(io)? {
                let m: Message = serde_json::from_str(&j.map_err(io)?).map_err(io)?;
                used.extend(m.emojis.iter().map(|e| e.hash));
            }
            let mut gone = 0;
            for h in old.iter().filter(|h| !used.contains(*h)) {
                gone += db
                    .execute("DELETE FROM emoji_images WHERE hash = ?1", [h])
                    .map_err(io)?;
            }
            Ok(gone)
        })
    }

    pub fn save_gif(&self, g: &SavedGif) -> Result<(), StoreError> {
        let json = serde_json::to_string(g).map_err(io)?;
        self.db()
            .execute(
                "INSERT OR REPLACE INTO saved_gifs (id, kind, hash, added, json) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![&g.id[..], g.kind.as_str(), &g.hash[..], g.added, json],
            )
            .map_err(io)?;
        Ok(())
    }

    fn gifs_where(&self, sql: &str, p: impl rusqlite::Params) -> Result<Vec<SavedGif>, StoreError> {
        let db = self.db();
        let mut q = db
            .prepare(&format!("SELECT json FROM saved_gifs WHERE {sql}"))
            .map_err(io)?;
        let rows = q.query_map(p, |r| r.get::<_, String>(0)).map_err(io)?;
        let mut out = Vec::new();
        for j in rows {
            if let Ok(g) = serde_json::from_str(&j.map_err(io)?) {
                out.push(g);
            }
        }
        Ok(out)
    }

    /// Saved GIFs of one kind, newest first.
    pub fn saved_gifs(&self, kind: GifKind) -> Result<Vec<SavedGif>, StoreError> {
        self.gifs_where("kind = ?1 ORDER BY added DESC, rowid DESC", [kind.as_str()])
    }

    pub fn saved_gif(&self, id: &AttId) -> Result<Option<SavedGif>, StoreError> {
        Ok(self.gifs_where("id = ?1", [&id[..]])?.pop())
    }

    pub fn saved_gif_by_hash(
        &self,
        kind: GifKind,
        hash: &[u8; 32],
    ) -> Result<Option<SavedGif>, StoreError> {
        Ok(self
            .gifs_where("kind = ?1 AND hash = ?2", params![kind.as_str(), &hash[..]])?
            .pop())
    }

    pub fn saved_gif_ids(&self) -> Result<HashSet<AttId>, StoreError> {
        let db = self.db();
        let mut q = db.prepare("SELECT id FROM saved_gifs").map_err(io)?;
        let rows = q.query_map([], |r| r.get::<_, Vec<u8>>(0)).map_err(io)?;
        let mut out = HashSet::new();
        for id in rows {
            if let Ok(id) = AttId::try_from(id.map_err(io)?.as_slice()) {
                out.insert(id);
            }
        }
        Ok(out)
    }

    pub fn remove_saved_gif(&self, id: &AttId) -> Result<(), StoreError> {
        self.db()
            .execute("DELETE FROM saved_gifs WHERE id = ?1", [&id[..]])
            .map_err(io)?;
        Ok(())
    }

    /// Notes how a call went, keeping the newest `CALL_LINES_KEPT` per contact.
    pub fn add_call_line(&self, line: &CallLine) -> Result<(), StoreError> {
        let kind = serde_json::to_value(line.kind).map_err(io)?;
        let kind = kind.as_str().unwrap_or_default().to_string();
        let db = self.db();
        db.execute(
            "INSERT OR REPLACE INTO call_lines (id, contact, ts, kind, secs) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![&line.id[..], &line.contact[..], line.ts, kind, line.secs],
        )
        .map_err(io)?;
        db.execute(
            "DELETE FROM call_lines WHERE contact = ?1 AND id NOT IN (
                 SELECT id FROM call_lines WHERE contact = ?1 ORDER BY ts DESC, id DESC LIMIT ?2)",
            params![&line.contact[..], CALL_LINES_KEPT as i64],
        )
        .map_err(io)?;
        Ok(())
    }

    /// A contact's call lines, oldest first.
    pub fn call_lines(&self, contact: &Key) -> Result<Vec<CallLine>, StoreError> {
        let db = self.db();
        let mut q = db
            .prepare("SELECT id, ts, kind, secs FROM call_lines WHERE contact = ?1 ORDER BY ts, id")
            .map_err(io)?;
        let rows = q
            .query_map([&contact[..]], |r| {
                Ok((
                    r.get::<_, Vec<u8>>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, u32>(3)?,
                ))
            })
            .map_err(io)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, ts, kind, secs) = row.map_err(io)?;
            let (Ok(id), Ok(kind)) = (
                <[u8; 16]>::try_from(id.as_slice()),
                serde_json::from_value(serde_json::Value::String(kind)),
            ) else {
                continue;
            };
            out.push(CallLine {
                id,
                contact: *contact,
                ts,
                kind,
                secs,
            });
        }
        Ok(out)
    }

    /// Also notes each new attachment: `local` if I sent it, else `fetching`.
    pub fn upsert_message(&self, m: &Message) -> Result<(), StoreError> {
        let json = serde_json::to_string(m).map_err(io)?;
        let db = self.db();
        db.execute(
            "INSERT INTO messages (id, contact, ts, pinned, files, json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET ts = excluded.ts, pinned = excluded.pinned,
             files = excluded.files, json = excluded.json",
            params![
                &m.id[..],
                &m.contact[..],
                m.ts,
                m.pinned,
                m.has_files(),
                json
            ],
        )
        .map_err(io)?;
        let state = if m.from_me {
            AttState::Local
        } else {
            AttState::Fetching
        };
        for a in &m.attachments {
            db.execute(
                "INSERT OR IGNORE INTO attachments (id, msg, contact, ts, state)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![&a.id[..], &m.id[..], &m.contact[..], m.ts, state.as_str()],
            )
            .map_err(io)?;
        }
        Ok(())
    }

    /// The message an attachment belongs to.
    pub fn attachment_owner(&self, id: &AttId) -> Result<Option<MsgId>, StoreError> {
        let v: Option<Vec<u8>> = self
            .db()
            .query_row(
                "SELECT msg FROM attachments WHERE id = ?1",
                [&id[..]],
                |r| r.get(0),
            )
            .optional()
            .map_err(io)?;
        Ok(v.and_then(|v| v.try_into().ok()))
    }

    pub fn att_state(&self, id: &AttId) -> Result<Option<AttState>, StoreError> {
        let v: Option<String> = self
            .db()
            .query_row(
                "SELECT state FROM attachments WHERE id = ?1",
                [&id[..]],
                |r| r.get(0),
            )
            .optional()
            .map_err(io)?;
        Ok(v.and_then(|s| AttState::parse(&s)))
    }

    /// False if there is no such attachment (its message is gone).
    pub fn set_att_state(&self, id: &AttId, state: AttState) -> Result<bool, StoreError> {
        let n = self
            .db()
            .execute(
                "UPDATE attachments SET state = ?2 WHERE id = ?1",
                params![&id[..], state.as_str()],
            )
            .map_err(io)?;
        Ok(n > 0)
    }

    /// Attachments still to fetch from `contact`, oldest message first.
    pub fn fetch_queue(&self, contact: &Key) -> Result<Vec<(MsgId, AttId)>, StoreError> {
        let db = self.db();
        let mut st = db
            .prepare(
                "SELECT msg, id FROM attachments WHERE contact = ?1 AND state = 'fetching'
                 ORDER BY ts, msg, rowid",
            )
            .map_err(io)?;
        let rows = st
            .query_map([&contact[..]], |r| {
                Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, Vec<u8>>(1)?))
            })
            .map_err(io)?;
        let mut out = Vec::new();
        for row in rows {
            let (m, a) = row.map_err(io)?;
            if let (Ok(m), Ok(a)) = (m.try_into(), a.try_into()) {
                out.push((m, a));
            }
        }
        Ok(out)
    }

    /// Every attachment that still has a message.
    pub fn attachment_ids(&self) -> Result<HashSet<AttId>, StoreError> {
        let db = self.db();
        let mut st = db.prepare("SELECT id FROM attachments").map_err(io)?;
        let rows = st.query_map([], |r| r.get::<_, Vec<u8>>(0)).map_err(io)?;
        let mut out = HashSet::new();
        for row in rows {
            if let Ok(id) = row.map_err(io)?.try_into() {
                out.insert(id);
            }
        }
        Ok(out)
    }

    pub fn delete_message(&self, id: &MsgId) -> Result<(), StoreError> {
        self.db()
            .execute("DELETE FROM messages WHERE id = ?1", [&id[..]])
            .map_err(io)?;
        Ok(())
    }

    pub fn message(&self, id: &MsgId) -> Result<Option<Message>, StoreError> {
        let j: Option<String> = self
            .db()
            .query_row("SELECT json FROM messages WHERE id = ?1", [&id[..]], |r| {
                r.get(0)
            })
            .optional()
            .map_err(io)?;
        j.map(|j| serde_json::from_str(&j).map_err(io)).transpose()
    }

    /// Up to `limit` messages older than `before` (or the newest), oldest first.
    pub fn messages(
        &self,
        contact: &Key,
        limit: usize,
        before: Option<(i64, MsgId)>,
    ) -> Result<Vec<Message>, StoreError> {
        let (bts, bid) = before.unwrap_or((i64::MAX, [0xff; 16]));
        let db = self.db();
        let mut st = db
            .prepare(
                "SELECT json FROM messages WHERE contact = ?1 AND (ts < ?2 OR (ts = ?2 AND id < ?3))
                 ORDER BY ts DESC, id DESC LIMIT ?4",
            )
            .map_err(io)?;
        let rows = st
            .query_map(params![&contact[..], bts, &bid[..], limit as i64], |r| {
                r.get::<_, String>(0)
            })
            .map_err(io)?;
        let mut out: Vec<Message> = rows
            .map(|j| serde_json::from_str(&j.map_err(io)?).map_err(io))
            .collect::<Result<_, _>>()?;
        out.reverse();
        Ok(out)
    }

    /// Up to `limit` messages with files in them, older than `before`, newest first.
    pub fn with_files(
        &self,
        chat: &Key,
        limit: usize,
        before: Option<(i64, MsgId)>,
    ) -> Result<Vec<Message>, StoreError> {
        let (bts, bid) = before.unwrap_or((i64::MAX, [0xff; 16]));
        let db = self.db();
        let mut st = db
            .prepare(
                "SELECT json FROM messages WHERE contact = ?1 AND files = 1
                 AND (ts < ?2 OR (ts = ?2 AND id < ?3))
                 ORDER BY ts DESC, id DESC LIMIT ?4",
            )
            .map_err(io)?;
        let rows = st
            .query_map(params![&chat[..], bts, &bid[..], limit as i64], |r| {
                r.get::<_, String>(0)
            })
            .map_err(io)?;
        rows.map(|j| serde_json::from_str(&j.map_err(io)?).map_err(io))
            .collect()
    }

    pub fn add_device(&self, key: &Key, name: &str, added_at: i64) -> Result<(), StoreError> {
        self.db()
            .execute(
                "INSERT OR REPLACE INTO devices (key, name, added_at, push) VALUES (?1, ?2, ?3, NULL)",
                params![&key[..], name, added_at],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Paired phones, oldest first.
    pub fn devices(&self) -> Result<Vec<Device>, StoreError> {
        let db = self.db();
        let mut st = db
            .prepare("SELECT key, name, added_at, push FROM devices ORDER BY added_at, key")
            .map_err(io)?;
        let rows = st
            .query_map([], |r| {
                let key: Vec<u8> = r.get(0)?;
                Ok((key, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .map_err(io)?;
        let mut out = vec![];
        for row in rows {
            let (key, name, added_at, push) = row.map_err(io)?;
            let key: Key = key.try_into().map_err(|_| io("bad device key"))?;
            out.push(Device {
                key,
                name,
                added_at,
                push,
            });
        }
        Ok(out)
    }

    pub fn is_device(&self, key: &Key) -> Result<bool, StoreError> {
        self.db()
            .query_row("SELECT 1 FROM devices WHERE key = ?1", [&key[..]], |_| {
                Ok(())
            })
            .optional()
            .map(|r| r.is_some())
            .map_err(io)
    }

    /// Unpairs a phone. False if it wasn't paired.
    pub fn remove_device(&self, key: &Key) -> Result<bool, StoreError> {
        let n = self
            .db()
            .execute("DELETE FROM devices WHERE key = ?1", [&key[..]])
            .map_err(io)?;
        Ok(n > 0)
    }

    pub fn set_push(&self, key: &Key, push: Option<&str>) -> Result<(), StoreError> {
        self.db()
            .execute(
                "UPDATE devices SET push = ?2 WHERE key = ?1",
                params![&key[..], push],
            )
            .map_err(io)?;
        Ok(())
    }

    pub fn setting(&self, name: &str) -> Result<Option<String>, StoreError> {
        self.db()
            .query_row("SELECT value FROM settings WHERE name = ?1", [name], |r| {
                r.get(0)
            })
            .optional()
            .map_err(io)
    }

    pub fn set_setting(&self, name: &str, value: &str) -> Result<(), StoreError> {
        self.db()
            .execute(
                "INSERT OR REPLACE INTO settings (name, value) VALUES (?1, ?2)",
                params![name, value],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Adds one unread message for `contact`; returns the new count.
    pub fn bump_unread(&self, contact: &Key) -> Result<u32, StoreError> {
        let db = self.db();
        db.execute(
            "INSERT INTO unread (contact, count) VALUES (?1, 1)
             ON CONFLICT(contact) DO UPDATE SET count = count + 1",
            [&contact[..]],
        )
        .map_err(io)?;
        db.query_row(
            "SELECT count FROM unread WHERE contact = ?1",
            [&contact[..]],
            |r| r.get(0),
        )
        .map_err(io)
    }

    pub fn clear_unread(&self, contact: &Key) -> Result<(), StoreError> {
        self.db()
            .execute("DELETE FROM unread WHERE contact = ?1", [&contact[..]])
            .map_err(io)?;
        Ok(())
    }

    /// Chats with unread messages and how many.
    pub fn unread_counts(&self) -> Result<Vec<(Key, u32)>, StoreError> {
        let db = self.db();
        let mut st = db
            .prepare("SELECT contact, count FROM unread")
            .map_err(io)?;
        let rows = st
            .query_map([], |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, u32>(1)?)))
            .map_err(io)?;
        let mut out = vec![];
        for row in rows {
            let (k, n) = row.map_err(io)?;
            out.push((k.try_into().map_err(|_| io("bad contact key"))?, n));
        }
        Ok(out)
    }

    /// Every pinned message for `contact`, however old, most recently pinned first.
    pub fn pinned(&self, contact: &Key) -> Result<Vec<Message>, StoreError> {
        let db = self.db();
        let mut st = db
            .prepare("SELECT json FROM messages WHERE contact = ?1 AND pinned = 1")
            .map_err(io)?;
        let rows = st
            .query_map([&contact[..]], |r| r.get::<_, String>(0))
            .map_err(io)?;
        let mut out: Vec<Message> = rows
            .map(|j| serde_json::from_str(&j.map_err(io)?).map_err(io))
            .collect::<Result<_, _>>()?;
        out.sort_by_key(|m| std::cmp::Reverse((m.pin_ts, m.ts, m.id)));
        Ok(out)
    }

    /// Unpinned messages for `contact`, newest first: (id, ts, grace_until).
    /// Deletes a message for good: a later pin can't bring it back.
    pub fn delete_forever(&self, id: &MsgId) -> Result<(), StoreError> {
        let db = self.db();
        db.execute("DELETE FROM messages WHERE id = ?1", [&id[..]])
            .map_err(io)?;
        db.execute(
            "INSERT OR IGNORE INTO tombstones (id) VALUES (?1)",
            [&id[..]],
        )
        .map_err(io)?;
        Ok(())
    }

    pub fn is_deleted_forever(&self, id: &MsgId) -> Result<bool, StoreError> {
        self.db()
            .query_row("SELECT 1 FROM tombstones WHERE id = ?1", [&id[..]], |_| {
                Ok(())
            })
            .optional()
            .map(|r| r.is_some())
            .map_err(io)
    }

    /// Messages that count toward the 1000 kept (not pinned, no files in them),
    /// newest first, after skipping the newest `skip`.
    pub fn unpinned_newest_first(
        &self,
        contact: &Key,
        skip: usize,
    ) -> Result<Vec<Message>, StoreError> {
        let db = self.db();
        let mut st = db
            .prepare(
                "SELECT json FROM messages WHERE contact = ?1 AND pinned = 0 AND files = 0 \
                 ORDER BY ts DESC, id DESC LIMIT -1 OFFSET ?2",
            )
            .map_err(io)?;
        let rows = st
            .query_map(rusqlite::params![&contact[..], skip as i64], |r| {
                r.get::<_, String>(0)
            })
            .map_err(io)?;
        rows.map(|j| serde_json::from_str(&j.map_err(io)?).map_err(io))
            .collect()
    }

    /// A time for a new message in `contact`'s chat that says it's from `ts`: that, unless
    /// it'd be cleared at once for being older than all that are kept. Then it's the newest.
    pub(crate) fn time_to_keep(&self, contact: &Key, ts: i64, now: i64) -> Result<i64, StoreError> {
        let db = self.db();
        let nth = |n: usize| {
            db.query_row(
                "SELECT ts FROM messages WHERE contact = ?1 AND pinned = 0 AND files = 0 \
                 ORDER BY ts DESC, id DESC LIMIT 1 OFFSET ?2",
                params![&contact[..], n as i64],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(io)
        };
        Ok(match (nth(RETAIN - 1)?, nth(0)?) {
            (Some(oldest), Some(newest)) if ts <= oldest => now.max(newest.saturating_add(1)),
            _ => ts,
        })
    }

    /// How many messages count toward the 1000 kept.
    pub fn count_unpinned(&self, contact: &Key) -> Result<usize, StoreError> {
        self.db()
            .query_row(
                "SELECT count(*) FROM messages WHERE contact = ?1 AND pinned = 0 AND files = 0",
                [&contact[..]],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n as usize)
            .map_err(io)
    }

    pub fn enqueue(&self, contact: &Key, ev: &Event) -> Result<(), StoreError> {
        let json = serde_json::to_string(ev).map_err(io)?;
        self.db()
            .execute(
                "INSERT INTO outbox (contact, event_id, json) VALUES (?1, ?2, ?3)",
                params![&contact[..], &ev.id[..], json],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Changes a queued event in place, keeping its place in line.
    pub fn replace_pending(&self, contact: &Key, ev: &Event) -> Result<(), StoreError> {
        let json = serde_json::to_string(ev).map_err(io)?;
        self.db()
            .execute(
                "UPDATE outbox SET json = ?3 WHERE contact = ?1 AND event_id = ?2",
                params![&contact[..], &ev.id[..], json],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Runs `f` as one transaction: all of its writes land, or none do. Inside another
    /// one it's part of that, so its error has to be passed on.
    pub fn atomically<T, E: From<StoreError>>(
        &self,
        f: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        let inside = self.tx.lock();
        if inside.get() {
            return f();
        }
        self.db().execute_batch("BEGIN IMMEDIATE").map_err(io)?;
        inside.set(true);
        let mut change = Change {
            store: self,
            inside: &inside,
            open: true,
        };
        let out = f()?;
        self.db().execute_batch("COMMIT").map_err(io)?;
        change.open = false;
        Ok(out)
    }

    pub fn pending(&self, contact: &Key) -> Result<Vec<Event>, StoreError> {
        let db = self.db();
        let mut st = db
            .prepare("SELECT json FROM outbox WHERE contact = ?1 ORDER BY seq")
            .map_err(io)?;
        let rows = st
            .query_map([&contact[..]], |r| r.get::<_, String>(0))
            .map_err(io)?;
        rows.map(|j| serde_json::from_str(&j.map_err(io)?).map_err(io))
            .collect()
    }

    pub fn ack(&self, contact: &Key, event_id: &[u8; 16]) -> Result<(), StoreError> {
        self.db()
            .execute(
                "DELETE FROM outbox WHERE contact = ?1 AND event_id = ?2",
                params![&contact[..], &event_id[..]],
            )
            .map_err(io)?;
        Ok(())
    }

    pub fn my_profile(&self) -> Result<Profile, StoreError> {
        let j: Option<String> = self
            .db()
            .query_row("SELECT json FROM profile WHERE id = 1", [], |r| r.get(0))
            .optional()
            .map_err(io)?;
        Ok(j.map(|j| serde_json::from_str(&j))
            .transpose()
            .map_err(io)?
            .unwrap_or_default())
    }

    pub fn set_my_profile(&self, p: &Profile) -> Result<(), StoreError> {
        let json = serde_json::to_string(p).map_err(io)?;
        self.db()
            .execute(
                "INSERT INTO profile (id, json) VALUES (1, ?1)
                 ON CONFLICT(id) DO UPDATE SET json = excluded.json",
                [json],
            )
            .map_err(io)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;

    const K1: [u8; 32] = [1; 32];

    fn contact(b: u8) -> Contact {
        Contact {
            key: [b; 32],
            nickname: Some("Sof".into()),
            name: None,
            avatar: None,
            added_at: 5,
        }
    }

    fn msg(c: u8, ts: i64, body: &str) -> Message {
        Message {
            id: new_id(ts),
            contact: [c; 32],
            from_me: true,
            ts,
            body: body.into(),
            reply_to: None,
            edited: false,
            deleted: false,
            pinned: false,
            pin_ts: 0,
            grace_until: None,
            status: MessageStatus::Waiting,
            reactions: vec![],
            from: None,
            others: vec![],
            attachments: vec![],
            preview: None,
            emojis: vec![],
        }
    }

    /// The schema as stage 1 shipped it.
    const SCHEMA_V1: &str = "
CREATE TABLE IF NOT EXISTS contacts (key BLOB PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS messages (
    id BLOB PRIMARY KEY, contact BLOB NOT NULL, ts INTEGER NOT NULL,
    pinned INTEGER NOT NULL, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS messages_by_contact ON messages(contact, ts, id);
CREATE TABLE IF NOT EXISTS outbox (
    seq INTEGER PRIMARY KEY AUTOINCREMENT, contact BLOB NOT NULL,
    event_id BLOB NOT NULL, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS profile (id INTEGER PRIMARY KEY CHECK (id = 1), json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS tombstones (id BLOB PRIMARY KEY);
PRAGMA user_version = 1;
";

    #[test]
    fn a_failed_change_takes_no_other_with_it() {
        let s = std::sync::Arc::new(Store::open_in_memory(&[1; 32]).unwrap());
        let (begun, wait) = std::sync::mpsc::channel();
        let other = std::thread::spawn({
            let s = s.clone();
            move || {
                wait.recv().unwrap();
                s.set_setting("theme", "dark").unwrap();
            }
        });
        let r: Result<(), StoreError> = s.atomically(|| {
            s.set_setting("name", "x")?;
            begun.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(200));
            // One inside another is part of it.
            s.atomically(|| s.set_setting("inner", "x"))?;
            Err(StoreError::WrongKey)
        });
        assert!(r.is_err());
        other.join().unwrap();
        assert_eq!(s.setting("theme").unwrap().as_deref(), Some("dark"));
        assert_eq!(s.setting("name").unwrap(), None);
        assert_eq!(s.setting("inner").unwrap(), None);
    }

    #[test]
    fn a_crash_in_a_change_loses_only_that_change() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let s = Store::open(&path, &[1; 32]).unwrap();
        let crash = std::panic::AssertUnwindSafe(|| {
            s.atomically(|| -> Result<(), StoreError> {
                s.set_setting("half", "x")?;
                panic!("on purpose");
            })
        });
        assert!(std::panic::catch_unwind(crash).is_err());
        assert_eq!(s.setting("half").unwrap(), None);
        s.atomically(|| s.set_setting("after", "kept")).unwrap();
        s.set_setting("plain", "kept").unwrap();
        drop(s);
        let s = Store::open(&path, &[1; 32]).unwrap();
        for name in ["after", "plain"] {
            assert_eq!(s.setting(name).unwrap().as_deref(), Some("kept"), "{name}");
        }
    }

    #[test]
    fn counting_messages_reads_no_messages() {
        let s = Store::open_in_memory(&[1; 32]).unwrap();
        let plan: String = s
            .db()
            .query_row(
                "EXPLAIN QUERY PLAN SELECT count(*) FROM messages \
                 WHERE contact = x'00' AND pinned = 0 AND files = 0",
                [],
                |r| r.get(3),
            )
            .unwrap();
        assert!(plan.contains("COVERING INDEX"), "{plan}");
    }

    #[test]
    fn migrates_v2_to_v3() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let m = msg(2, 100, "from the phone stage");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(K1)))
                .unwrap();
            db.execute_batch(SCHEMA_V1).unwrap();
            db.execute_batch(SCHEMA_V2).unwrap();
            db.execute(
                "INSERT INTO messages (id, contact, ts, pinned, json) VALUES (?1, ?2, ?3, 0, ?4)",
                params![
                    &m.id[..],
                    &m.contact[..],
                    m.ts,
                    serde_json::to_string(&m).unwrap()
                ],
            )
            .unwrap();
        }
        let s = Store::open(&path, &K1).unwrap();
        assert_eq!(s.message(&m.id).unwrap(), Some(m));
        let v: i64 = s
            .db()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 11);
        assert!(s.attachment_ids().unwrap().is_empty());
    }

    #[test]
    fn migrates_v1_database_keeping_messages() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let m = msg(2, 100, "from stage one");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(K1)))
                .unwrap();
            db.execute_batch(SCHEMA_V1).unwrap();
            db.execute(
                "INSERT INTO messages (id, contact, ts, pinned, json) VALUES (?1, ?2, ?3, 0, ?4)",
                params![
                    &m.id[..],
                    &m.contact[..],
                    m.ts,
                    serde_json::to_string(&m).unwrap()
                ],
            )
            .unwrap();
        }
        let s = Store::open(&path, &K1).unwrap();
        assert_eq!(s.message(&m.id).unwrap(), Some(m));
        let v: i64 = s
            .db()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 11);
        s.add_device(&[9; 32], "iPhone", 7).unwrap();
        drop(s);
        // Reopening a v2 database changes nothing.
        let s = Store::open(&path, &K1).unwrap();
        assert_eq!(s.devices().unwrap().len(), 1);
    }

    #[test]
    fn devices_roundtrip_and_remove() {
        let s = Store::open_in_memory(&K1).unwrap();
        s.add_device(&[9; 32], "Her iPhone", 7).unwrap();
        s.add_device(&[8; 32], "My iPhone", 8).unwrap();
        s.set_push(&[9; 32], Some("{\"endpoint\":\"x\"}")).unwrap();
        let d = s.devices().unwrap();
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].key, [9; 32]);
        assert_eq!(d[0].name, "Her iPhone");
        assert_eq!(d[0].added_at, 7);
        assert_eq!(d[0].push.as_deref(), Some("{\"endpoint\":\"x\"}"));
        assert_eq!(d[1].push, None);
        assert!(s.remove_device(&[9; 32]).unwrap());
        assert!(!s.remove_device(&[9; 32]).unwrap());
        assert_eq!(s.devices().unwrap().len(), 1);
        assert!(s.is_device(&[8; 32]).unwrap());
        assert!(!s.is_device(&[9; 32]).unwrap());
    }

    #[test]
    fn settings_roundtrip() {
        let s = Store::open_in_memory(&K1).unwrap();
        assert_eq!(s.setting("vapid").unwrap(), None);
        s.set_setting("vapid", "abc").unwrap();
        s.set_setting("vapid", "def").unwrap();
        assert_eq!(s.setting("vapid").unwrap().as_deref(), Some("def"));
    }

    #[test]
    fn unread_bump_and_clear() {
        let s = Store::open_in_memory(&K1).unwrap();
        assert_eq!(s.bump_unread(&[2; 32]).unwrap(), 1);
        assert_eq!(s.bump_unread(&[2; 32]).unwrap(), 2);
        assert_eq!(s.bump_unread(&[3; 32]).unwrap(), 1);
        let mut all = s.unread_counts().unwrap();
        all.sort();
        assert_eq!(all, vec![([2; 32], 2), ([3; 32], 1)]);
        s.clear_unread(&[2; 32]).unwrap();
        assert_eq!(s.unread_counts().unwrap(), vec![([3; 32], 1)]);
    }

    #[test]
    fn pinned_lists_all_pins_newest_pin_first() {
        let s = Store::open_in_memory(&K1).unwrap();
        s.add_contact(&contact(2)).unwrap();
        s.add_contact(&contact(3)).unwrap();
        let mut pins = vec![];
        for i in 0..200 {
            let mut m = msg(2, 1000 + i, &format!("m{i}"));
            // Pinned in the order b (oldest message), a, c.
            let pin_ts = match i {
                0 => Some(50),
                100 => Some(40),
                199 => Some(60),
                _ => None,
            };
            if let Some(t) = pin_ts {
                m.pinned = true;
                m.pin_ts = t;
                pins.push(m.clone());
            }
            s.upsert_message(&m).unwrap();
        }
        let mut other = msg(3, 5, "elsewhere");
        other.pinned = true;
        other.pin_ts = 99;
        s.upsert_message(&other).unwrap();

        let got: Vec<_> = s
            .pinned(&[2; 32])
            .unwrap()
            .into_iter()
            .map(|m| m.body)
            .collect();
        assert_eq!(got, vec!["m199", "m0", "m100"]);
        assert!(pins.iter().all(|p| p.pinned));
    }

    #[test]
    fn roundtrip_contact_and_message() {
        let s = Store::open_in_memory(&K1).unwrap();
        s.add_contact(&contact(2)).unwrap();
        assert_eq!(s.contacts().unwrap(), vec![contact(2)]);
        let mut m = msg(2, 100, "hi");
        m.reactions = vec![("❤️".into(), false)];
        s.upsert_message(&m).unwrap();
        assert_eq!(s.message(&m.id).unwrap(), Some(m));
    }

    #[test]
    fn messages_page_newest_last() {
        let s = Store::open_in_memory(&K1).unwrap();
        s.add_contact(&contact(2)).unwrap();
        for ts in [300, 100, 200] {
            s.upsert_message(&msg(2, ts, &ts.to_string())).unwrap();
        }
        let page: Vec<_> = s
            .messages(&[2; 32], 2, None)
            .unwrap()
            .into_iter()
            .map(|m| m.ts)
            .collect();
        assert_eq!(page, vec![200, 300]);
        let older: Vec<_> = s
            .messages(&[2; 32], 10, Some((200, [0; 16])))
            .unwrap()
            .into_iter()
            .map(|m| m.ts)
            .collect();
        assert_eq!(older, vec![100]);
    }

    #[test]
    fn outbox_ack_removes() {
        let s = Store::open_in_memory(&K1).unwrap();
        let ev = Event {
            id: [9; 16],
            ts: 1,
            body: EventBody::Delete { id: [1; 16] },
        };
        s.enqueue(&[2; 32], &ev).unwrap();
        assert_eq!(s.pending(&[2; 32]).unwrap(), vec![ev]);
        s.ack(&[2; 32], &[9; 16]).unwrap();
        assert!(s.pending(&[2; 32]).unwrap().is_empty());
    }

    #[test]
    fn wrong_key_fails_without_destroying() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("y.db");
        Store::open(&path, &K1)
            .unwrap()
            .add_contact(&contact(2))
            .unwrap();
        assert!(matches!(
            Store::open(&path, &[7; 32]),
            Err(StoreError::WrongKey)
        ));
        assert_eq!(
            Store::open(&path, &K1).unwrap().contacts().unwrap(),
            vec![contact(2)]
        );
    }

    #[test]
    fn file_is_not_plaintext() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("y.db");
        {
            let s = Store::open(&path, &K1).unwrap();
            s.add_contact(&contact(2)).unwrap();
            s.upsert_message(&msg(2, 1, "hello-secret")).unwrap();
        }
        let raw = std::fs::read(&path).unwrap();
        assert!(!raw.windows(12).any(|w| w == b"hello-secret"));
    }

    #[test]
    fn busy_database_waits_instead_of_failing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let store = Store::open(&path, &K1).unwrap();
        // Another connection (say, a second app instance) holds a write lock briefly.
        let other = Connection::open(&path).unwrap();
        other
            .execute_batch(&format!(
                "PRAGMA key = \"x'{}'\"; BEGIN IMMEDIATE;",
                hex::encode(K1)
            ))
            .unwrap();
        let holder = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            other.execute_batch("COMMIT").unwrap();
        });
        store
            .add_contact(&contact(3))
            .expect("write should wait for the lock");
        holder.join().unwrap();
        assert_eq!(store.contacts().unwrap().len(), 1);
    }

    fn line(contact: u8, ts: i64, kind: CallLineKind) -> CallLine {
        let mut id = [0u8; 16];
        id[..8].copy_from_slice(&ts.to_le_bytes());
        id[8] = contact;
        CallLine {
            id,
            contact: [contact; 32],
            ts,
            kind,
            secs: if kind == CallLineKind::Call { 60 } else { 0 },
        }
    }

    #[test]
    fn call_lines_round_trip_oldest_first() {
        let s = Store::open_in_memory(&K1).unwrap();
        let a = line(2, 300, CallLineKind::Call);
        let b = line(2, 100, CallLineKind::Missed);
        let other = line(3, 200, CallLineKind::NoAnswer);
        for l in [&a, &b, &other] {
            s.add_call_line(l).unwrap();
        }
        assert_eq!(s.call_lines(&[2; 32]).unwrap(), vec![b, a]);
        assert_eq!(s.call_lines(&[3; 32]).unwrap(), vec![other]);
    }

    #[test]
    fn call_lines_cap_500() {
        let s = Store::open_in_memory(&K1).unwrap();
        for ts in 0..505 {
            s.add_call_line(&line(2, ts, CallLineKind::Missed)).unwrap();
        }
        let lines = s.call_lines(&[2; 32]).unwrap();
        assert_eq!(lines.len(), 500);
        assert_eq!(lines[0].ts, 5);
        assert_eq!(lines[499].ts, 504);
    }

    #[test]
    fn remove_contact_drops_call_lines() {
        let s = Store::open_in_memory(&K1).unwrap();
        s.add_call_line(&line(2, 1, CallLineKind::Refused)).unwrap();
        s.add_call_line(&line(3, 1, CallLineKind::Cancelled))
            .unwrap();
        s.remove_contact(&[2; 32]).unwrap();
        assert!(s.call_lines(&[2; 32]).unwrap().is_empty());
        assert_eq!(s.call_lines(&[3; 32]).unwrap().len(), 1);
    }

    #[test]
    fn call_lines_not_counted_as_messages() {
        let s = Store::open_in_memory(&K1).unwrap();
        for ts in 0..20 {
            s.add_call_line(&line(2, ts, CallLineKind::Declined))
                .unwrap();
        }
        assert!(s.messages(&[2; 32], 50, None).unwrap().is_empty());
        crate::apply::trim(&s, &[2; 32], 10_000_000_000, true).unwrap();
        assert_eq!(s.call_lines(&[2; 32]).unwrap().len(), 20);
    }

    /// Files sent before the update are kept from then on, too.
    #[test]
    fn migrates_files_to_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let with = |b: u8, mime: &str| {
            let mut m = msg(2, b as i64, "x");
            m.id = [b; 16];
            m.attachments = vec![crate::Attachment {
                id: [b; 16],
                name: "a".into(),
                mime: mime.into(),
                size: 1,
                hash: [0; 32],
                thumb: None,
                width: None,
                height: None,
                duration_ms: None,
            }];
            m
        };
        let mut plain = msg(2, 50, "words");
        plain.id = [50; 16];
        // As old as they come: no list of attachments at all.
        let mut old = serde_json::to_value(&plain).unwrap();
        old.as_object_mut().unwrap().remove("attachments");
        let rows: [([u8; 16], serde_json::Value); 3] = [
            (
                [1; 16],
                serde_json::to_value(with(1, "application/pdf")).unwrap(),
            ),
            ([2; 16], serde_json::to_value(with(2, "image/gif")).unwrap()),
            ([50; 16], old),
        ];
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(K1)))
                .unwrap();
            db.execute_batch(SCHEMA_V1).unwrap();
            for (id, json) in rows {
                db.execute(
                    "INSERT INTO messages (id, contact, ts, pinned, json) VALUES (?1, ?2, 1, 0, ?3)",
                    params![&id[..], &[2u8; 32][..], json.to_string()],
                )
                .unwrap();
            }
        }
        // Opened twice: the second time there's nothing left to do.
        for _ in 0..2 {
            let s = Store::open(&path, &K1).unwrap();
            let l = s.with_files(&[2; 32], 10, None).unwrap();
            assert_eq!(l.iter().map(|m| m.id).collect::<Vec<_>>(), [[1; 16]]);
            assert_eq!(s.count_unpinned(&[2; 32]).unwrap(), 2);
        }
    }

    #[test]
    fn migrates_v3_to_v4() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        let m = msg(2, 100, "from the photos stage");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(K1)))
                .unwrap();
            db.execute_batch(SCHEMA_V1).unwrap();
            db.execute_batch(SCHEMA_V2).unwrap();
            db.execute_batch(SCHEMA_V3).unwrap();
            db.execute(
                "INSERT INTO messages (id, contact, ts, pinned, json) VALUES (?1, ?2, ?3, 0, ?4)",
                params![
                    &m.id[..],
                    &m.contact[..],
                    m.ts,
                    serde_json::to_string(&m).unwrap()
                ],
            )
            .unwrap();
        }
        let s = Store::open(&path, &K1).unwrap();
        assert_eq!(s.message(&m.id).unwrap(), Some(m));
        let v: i64 = s
            .db()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 11);
        s.add_call_line(&line(2, 5, CallLineKind::Call)).unwrap();
        assert_eq!(s.call_lines(&[2; 32]).unwrap().len(), 1);
    }

    fn gif(b: u8, kind: GifKind, added: i64) -> SavedGif {
        SavedGif {
            id: [b; 16],
            kind,
            name: format!("g{b}.gif"),
            size: 100 + b as u64,
            hash: [b; 32],
            width: Some(10),
            height: Some(20),
            added,
        }
    }

    #[test]
    fn saved_gifs_roundtrip() {
        let s = Store::open_in_memory(&K1).unwrap();
        let a = gif(1, GifKind::Favorite, 10);
        let b = gif(2, GifKind::Favorite, 20);
        let up = gif(3, GifKind::Upload, 5);
        for g in [&a, &b, &up] {
            s.save_gif(g).unwrap();
        }
        assert_eq!(
            s.saved_gifs(GifKind::Favorite).unwrap(),
            vec![b.clone(), a.clone()]
        );
        assert_eq!(s.saved_gifs(GifKind::Upload).unwrap(), vec![up.clone()]);
        assert_eq!(s.saved_gif(&[3; 16]).unwrap(), Some(up.clone()));
        assert_eq!(
            s.saved_gif_by_hash(GifKind::Favorite, &[1; 32]).unwrap(),
            Some(a.clone())
        );
        assert_eq!(
            s.saved_gif_by_hash(GifKind::Upload, &[1; 32]).unwrap(),
            None
        );
        assert!(s.saved_gif_ids().unwrap().contains(&[2; 16]));
        s.remove_saved_gif(&[1; 16]).unwrap();
        assert_eq!(s.saved_gifs(GifKind::Favorite).unwrap(), vec![b]);
    }

    #[test]
    fn migrates_v4_to_v5() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(K1)))
                .unwrap();
            for v in [SCHEMA_V1, SCHEMA_V2, SCHEMA_V3, SCHEMA_V4] {
                db.execute_batch(v).unwrap();
            }
        }
        let s = Store::open(&path, &K1).unwrap();
        let v: i64 = s
            .db()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 11);
        s.save_gif(&gif(1, GifKind::Upload, 1)).unwrap();
        assert_eq!(s.saved_gifs(GifKind::Upload).unwrap().len(), 1);
    }

    #[test]
    fn migrates_v5_to_v6() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db");
        {
            let db = Connection::open(&path).unwrap();
            db.execute_batch(&format!("PRAGMA key = \"x'{}'\";", hex::encode(K1)))
                .unwrap();
            for v in [SCHEMA_V1, SCHEMA_V2, SCHEMA_V3, SCHEMA_V4, SCHEMA_V5] {
                db.execute_batch(v).unwrap();
            }
        }
        let s = Store::open(&path, &K1).unwrap();
        let v: i64 = s
            .db()
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v, 11);
        assert!(s.add_my_emoji("cat", b"img", 1).unwrap());
    }

    fn names(list: Vec<EmojiRef>) -> Vec<String> {
        list.into_iter().map(|e| e.name).collect()
    }

    #[test]
    fn my_emojis_roundtrip() {
        let s = Store::open_in_memory(&K1).unwrap();
        assert!(s.add_my_emoji("cat", b"one", 1).unwrap());
        assert!(s.add_my_emoji("ant", b"two", 1).unwrap());
        assert!(!s.add_my_emoji("cat", b"three", 1).unwrap(), "name taken");
        assert_eq!(names(s.my_emojis().unwrap()), ["ant", "cat"]);
        assert_eq!(s.emoji_image(&hash_of(b"one")).unwrap().unwrap(), b"one");
        assert!(!s.rename_my_emoji("cat", "ant").unwrap(), "name taken");
        assert!(!s.rename_my_emoji("nope", "new").unwrap());
        assert!(s.rename_my_emoji("cat", "kitty").unwrap());
        s.remove_my_emoji("ant").unwrap();
        assert_eq!(names(s.my_emojis().unwrap()), ["kitty"]);
    }

    #[test]
    fn contact_emojis_are_separate_and_go_with_the_contact() {
        let s = Store::open_in_memory(&K1).unwrap();
        s.add_contact(&contact(2)).unwrap();
        s.add_my_emoji("cat", b"mine", 1).unwrap();
        let list = |names: &[(&str, &[u8])]| -> Vec<EmojiRef> {
            names
                .iter()
                .map(|(n, d)| EmojiRef {
                    name: n.to_string(),
                    hash: hash_of(d),
                })
                .collect()
        };
        s.set_contact_emojis(
            &[2; 32],
            &list(&[("cat", b"mine"), ("dog", b"d"), ("pup", b"d")]),
        )
        .unwrap();
        // Mine is here already, and one picture under two names is asked for once.
        assert_eq!(s.missing_emoji_images(&[2; 32]).unwrap(), [hash_of(b"d")]);
        s.set_contact_emojis(&[2; 32], &list(&[("owl", b"o")]))
            .unwrap();
        assert_eq!(names(s.contact_emojis(&[2; 32]).unwrap()), ["owl"]);
        s.remove_contact(&[2; 32]).unwrap();
        assert!(s.contact_emojis(&[2; 32]).unwrap().is_empty());
        assert_eq!(names(s.my_emojis().unwrap()), ["cat"]);
    }

    #[test]
    fn sweep_keeps_pictures_in_use() {
        let s = Store::open_in_memory(&K1).unwrap();
        s.add_my_emoji("listed", b"listed", 1).unwrap();
        for d in [&b"used"[..], b"unused"] {
            s.save_emoji_image(&hash_of(d), d, 1).unwrap();
        }
        s.save_emoji_image(&hash_of(b"new"), b"new", 100).unwrap();
        let mut m = msg(2, 1, ":old:");
        m.emojis = vec![EmojiRef {
            name: "old".into(),
            hash: hash_of(b"used"),
        }];
        s.upsert_message(&m).unwrap();
        assert_eq!(s.sweep_emoji_images(50).unwrap(), 1);
        for (d, kept) in [
            (&b"listed"[..], true),
            (b"used", true),
            (b"unused", false),
            (b"new", true),
        ] {
            assert_eq!(s.emoji_image(&hash_of(d)).unwrap().is_some(), kept);
        }
    }
}
