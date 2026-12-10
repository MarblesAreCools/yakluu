//! Encrypted SQLite (SQLCipher) store.
//!
//! Rows keep a few index columns plus the full record as JSON, so the schema
//! stays small while the types evolve.

use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::model::{Contact, Event, Key, Message, MsgId, Profile};

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum StoreError {
    #[error("Your message database couldn't be unlocked.")]
    WrongKey,
    #[error("Database error: {0}")]
    Io(String),
}

fn io<E: std::fmt::Display>(e: E) -> StoreError {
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
PRAGMA user_version = 1;
";

pub struct Store {
    db: Mutex<Connection>,
    /// Held for the length of `atomically`, so two transactions can't nest.
    tx: Mutex<()>,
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
        Ok(Store {
            db: Mutex::new(db),
            tx: Mutex::new(()),
        })
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().expect("store lock")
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
        Ok(())
    }

    pub fn upsert_message(&self, m: &Message) -> Result<(), StoreError> {
        let json = serde_json::to_string(m).map_err(io)?;
        self.db()
            .execute(
                "INSERT INTO messages (id, contact, ts, pinned, json) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(id) DO UPDATE SET ts = excluded.ts, pinned = excluded.pinned,
                 json = excluded.json",
                params![&m.id[..], &m.contact[..], m.ts, m.pinned, json],
            )
            .map_err(io)?;
        Ok(())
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
        out.sort_by(|a, b| (b.pin_ts, b.ts, b.id).cmp(&(a.pin_ts, a.ts, a.id)));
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

    /// Unpinned messages, newest first, after skipping the newest `skip`.
    pub fn unpinned_newest_first(
        &self,
        contact: &Key,
        skip: usize,
    ) -> Result<Vec<Message>, StoreError> {
        let db = self.db();
        let mut st = db
            .prepare(
                "SELECT json FROM messages WHERE contact = ?1 AND pinned = 0 \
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

    pub fn count_unpinned(&self, contact: &Key) -> Result<usize, StoreError> {
        self.db()
            .query_row(
                "SELECT count(*) FROM messages WHERE contact = ?1 AND pinned = 0",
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

    /// Runs `f` as one transaction: all of its writes land, or none do.
    pub fn atomically<T, E: From<StoreError>>(
        &self,
        f: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        let _one_at_a_time = self.tx.lock().expect("tx lock");
        self.db().execute_batch("BEGIN IMMEDIATE").map_err(io)?;
        let out = f();
        let end = if out.is_ok() { "COMMIT" } else { "ROLLBACK" };
        self.db().execute_batch(end).map_err(io)?;
        out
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
        }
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

        let got: Vec<_> = s.pinned(&[2; 32]).unwrap().into_iter().map(|m| m.body).collect();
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
}
