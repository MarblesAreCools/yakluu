//! The vault: files people keep for each other, beside the chat.
//!
//! Each side owns the items it added for a contact and sends that list at the
//! start of a session and after each change, like custom emoji. The receiver
//! keeps what it already has: taking an item off a list never deletes a copy
//! that arrived. Bytes travel over `yakluu/files/1` (see `files`).

use std::collections::HashSet;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::live::LiveId;
use crate::media::{MediaError, MediaStore};
use crate::model::{Key, MAX_FILE_NAME};
use crate::store::{io, Store, StoreError};

pub type VaultId = [u8; 16];

pub const MAX_VAULT_FILE: u64 = 2 * 1024 * 1024 * 1024;
/// Items one person can have in the vault with one contact.
pub const MAX_VAULT_ITEMS: usize = 1000;
/// Items per `Vault` frame, so the longest names and notes still fit.
pub const VAULT_BATCH: usize = 100;
pub const MAX_VAULT_NOTE: usize = 500;
/// Files arrive by themselves up to this size, while the contact's files here
/// stay under a total, and with this much of the disk left over.
pub const AUTO_FILE: u64 = 500 * 1024 * 1024;
pub const AUTO_TOTAL: u64 = 10 * 1024 * 1024 * 1024;
pub const AUTO_SPARE: u64 = 5 * 1024 * 1024 * 1024;
const MAX_FOLDER: usize = 200;
const MAX_FOLDER_PARTS: usize = 8;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct VaultItem {
    pub id: VaultId,
    /// `/`-separated, or empty for none.
    pub folder: String,
    pub name: String,
    pub size: u64,
    /// BLAKE3 of the whole file.
    pub hash: [u8; 32],
    pub ts: i64,
    #[serde(default)]
    pub note: String,
    /// The live folder it's a version of a file in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<LiveId>,
}

/// Where an item's bytes are: mine, not asked for yet, on the way, here, or given up on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum VaultState {
    Local,
    Waiting,
    Fetching,
    Done,
    Failed,
}

impl VaultState {
    fn as_str(self) -> &'static str {
        match self {
            VaultState::Local => "local",
            VaultState::Waiting => "waiting",
            VaultState::Fetching => "fetching",
            VaultState::Done => "done",
            VaultState::Failed => "failed",
        }
    }

    fn parse(s: &str) -> VaultState {
        match s {
            "local" => VaultState::Local,
            "fetching" => VaultState::Fetching,
            "done" => VaultState::Done,
            "failed" => VaultState::Failed,
            _ => VaultState::Waiting,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VaultRow {
    pub item: VaultItem,
    pub contact: Key,
    pub mine: bool,
    pub state: VaultState,
    /// When it was added here: my own clock, unlike `item.ts`.
    pub seen: i64,
    /// Mine: the contact has all of it.
    pub delivered: bool,
    /// Theirs: they took it off their list, and this copy stays.
    pub gone: bool,
}

type VaultQueue = (Vec<VaultId>, Vec<(VaultId, u64)>, bool);

/// What's to be downloaded, what isn't, and whether that's news.
struct Queue {
    next: Vec<VaultId>,
    left: Vec<VaultId>,
    /// Of those: what would come if the disk weren't so full.
    short: Vec<(VaultId, u64)>,
    picked: bool,
}

/// What a contact's new list changed.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct VaultChange {
    pub added: Vec<VaultId>,
    /// Unfinished items that are gone: whatever arrived of them can be deleted.
    pub dropped: Vec<VaultId>,
    /// Anything to show differently.
    pub changed: bool,
}

/// A name that is safe as a file or folder name on Windows and macOS.
fn valid_part(p: &str) -> bool {
    let stem = p.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_uppercase();
    let device = matches!(
        upper.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ["COM", "LPT"].iter().any(|d| {
        upper.strip_prefix(d).is_some_and(|n| {
            let mut n = n.chars();
            matches!(n.next(), Some('0'..='9' | '¹' | '²' | '³')) && n.next().is_none()
        })
    });
    !p.is_empty()
        && !device
        && !p.starts_with(' ')
        && !p.ends_with([' ', '.'])
        && !p
            .chars()
            .any(|c| c.is_control() || r#"/\:*?"<>|"#.contains(c) || hides_text(c))
}

/// Characters that make a name read differently from what it is (`exe.png` tricks).
fn hides_text(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

pub fn valid_name(name: &str) -> bool {
    valid_part(name) && name.chars().count() <= MAX_FILE_NAME && name.len() <= 255
}

/// `""`, `"Map"` or `"Map/Lobby"`.
pub fn valid_folder(folder: &str) -> bool {
    folder.is_empty()
        || folder.len() <= MAX_FOLDER
            && folder.split('/').count() <= MAX_FOLDER_PARTS
            && folder.split('/').all(valid_part)
}

pub fn valid_note(note: &str) -> bool {
    note.chars().count() <= MAX_VAULT_NOTE && !note.chars().any(|c| c.is_control() && c != '\n')
}

pub fn valid_item(i: &VaultItem) -> bool {
    valid_name(&i.name)
        && valid_folder(&i.folder)
        && valid_note(&i.note)
        && i.size <= MAX_VAULT_FILE
}

pub fn valid_items(items: &[VaultItem]) -> bool {
    let mut ids = HashSet::new();
    items.len() <= MAX_VAULT_ITEMS && items.iter().all(|i| valid_item(i) && ids.insert(i.id))
}

/// True if a file may come without asking. `used`: what the contact's files
/// take up here already; `free`: disk space, if known.
pub fn auto_fetch(size: u64, used: u64, free: Option<u64>) -> bool {
    size <= AUTO_FILE
        && used.saturating_add(size) <= AUTO_TOTAL
        && free.is_none_or(|f| f >= size.saturating_add(AUTO_SPARE))
}

#[derive(Debug, thiserror::Error)]
pub enum PutError {
    #[error("The vault holds at most {MAX_VAULT_ITEMS} files per person. Delete some first.")]
    Full,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Media(#[from] MediaError),
}

/// Puts staged files in the vault for `contact`, all or none. `staged` is a
/// folder with the same key. The cleanup waits meanwhile: it would delete
/// files that are here but not listed yet.
pub fn put(
    store: &Store,
    media: &MediaStore,
    staged: &MediaStore,
    contact: &Key,
    items: &[VaultItem],
    now: i64,
) -> Result<(), PutError> {
    let _hold = media.hold();
    let result = (|| {
        for i in items {
            media.adopt(staged, &i.id)?;
        }
        if store.vault_add(contact, items, now)? {
            Ok(())
        } else {
            Err(PutError::Full)
        }
    })();
    if result.is_err() {
        items.iter().for_each(|i| media.remove(&i.id));
    }
    result
}

/// Version 7 (vault). `hidden`: one of theirs I deleted while it's still on
/// their list, remembered so the next list doesn't bring it back.
pub(crate) const SCHEMA_V7: &str = "
CREATE TABLE IF NOT EXISTS vault (
    id BLOB PRIMARY KEY, contact BLOB NOT NULL, mine INTEGER NOT NULL,
    state TEXT NOT NULL, seen INTEGER NOT NULL, delivered INTEGER NOT NULL DEFAULT 0,
    gone INTEGER NOT NULL DEFAULT 0, hidden INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS vault_by_contact ON vault(contact, mine);
PRAGMA user_version = 7;
";

const COLUMNS: &str = "contact, mine, state, seen, delivered, gone, json";

fn row(r: &rusqlite::Row) -> rusqlite::Result<(VaultRow, String)> {
    let state: String = r.get(2)?;
    let json: String = r.get(6)?;
    let empty = VaultItem {
        id: [0; 16],
        folder: String::new(),
        name: String::new(),
        size: 0,
        hash: [0; 32],
        ts: 0,
        note: String::new(),
        live: None,
    };
    Ok((
        VaultRow {
            item: empty,
            contact: r.get(0)?,
            mine: r.get(1)?,
            state: VaultState::parse(&state),
            seen: r.get(3)?,
            delivered: r.get(4)?,
            gone: r.get(5)?,
        },
        json,
    ))
}

fn parsed(r: rusqlite::Result<(VaultRow, String)>) -> Result<VaultRow, StoreError> {
    let (mut row, json) = r.map_err(io)?;
    row.item = serde_json::from_str(&json).map_err(io)?;
    Ok(row)
}

impl Store {
    fn vault_query(
        &self,
        filter: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<VaultRow>, StoreError> {
        let db = self.db();
        let sql =
            format!("SELECT {COLUMNS} FROM vault WHERE {filter} ORDER BY seen DESC, rowid DESC");
        let mut q = db.prepare(&sql).map_err(io)?;
        let rows = q.query_map(args, row).map_err(io)?;
        rows.map(parsed).collect()
    }

    /// Everything to show, newest first: all of it, or what one contact and I share.
    pub fn vault_rows(&self, contact: Option<&Key>) -> Result<Vec<VaultRow>, StoreError> {
        match contact {
            Some(c) => self.vault_query("hidden = 0 AND contact = ?1", [&c[..]]),
            None => self.vault_query("hidden = 0", []),
        }
    }

    pub fn vault_row(&self, id: &VaultId) -> Result<Option<VaultRow>, StoreError> {
        Ok(self.vault_query("hidden = 0 AND id = ?1", [&id[..]])?.pop())
    }

    /// What I offer `contact`, oldest first.
    pub fn vault_mine(&self, contact: &Key) -> Result<Vec<VaultItem>, StoreError> {
        let rows = self.vault_query("mine = 1 AND contact = ?1", [&contact[..]])?;
        Ok(rows.into_iter().rev().map(|r| r.item).collect())
    }

    /// Their items that are here in full.
    pub fn vault_have(&self, contact: &Key) -> Result<Vec<VaultId>, StoreError> {
        let rows = self.vault_query(
            "mine = 0 AND gone = 0 AND state = 'done' AND contact = ?1",
            [&contact[..]],
        )?;
        Ok(rows.into_iter().map(|r| r.item.id).collect())
    }

    /// Every item whose bytes belong here.
    pub fn vault_ids(&self) -> Result<HashSet<VaultId>, StoreError> {
        let rows = self.vault_rows(None)?;
        Ok(rows.into_iter().map(|r| r.item.id).collect())
    }

    /// What to download from `contact`, oldest first. Marks the waiting ones
    /// that may come by themselves; true if it marked any. In between: what
    /// doesn't come only because the disk is too full, with its size.
    pub fn vault_queue(&self, contact: &Key, free: Option<u64>) -> Result<VaultQueue, StoreError> {
        let q = self.queue(contact, free, true)?;
        Ok((q.next, q.short, q.picked))
    }

    fn queue(&self, contact: &Key, free: Option<u64>, mark: bool) -> Result<Queue, StoreError> {
        // One at a time: every contact's downloads share the same disk.
        self.atomically(|| {
            let coming = |r: &VaultRow| r.state == VaultState::Fetching;
            let size = |r: &VaultRow| r.item.size;
            let mut rows = self.vault_query("hidden = 0 AND mine = 0", [])?;
            // What's on its way, from anyone, will take its space too.
            let on_way: u64 = rows.iter().filter(|r| coming(r)).map(size).sum();
            let mut free = free.map(|f| f.saturating_sub(on_way));
            rows.retain(|r| r.contact == *contact);
            rows.reverse();
            let kept = |r: &&VaultRow| coming(r) || r.state == VaultState::Done;
            let mut used: u64 = rows.iter().filter(kept).map(size).sum();
            let mut picked = false;
            let mut left = Vec::new();
            let mut short = Vec::new();
            for r in &mut rows {
                let size = r.item.size;
                if r.state == VaultState::Waiting && auto_fetch(size, used, free) {
                    r.state = VaultState::Fetching;
                    used += size;
                    free = free.map(|f| f - size);
                    if mark {
                        picked |= self.vault_set_state(&r.item.id, VaultState::Fetching)?;
                    }
                } else if matches!(r.state, VaultState::Waiting | VaultState::Failed) {
                    left.push(r.item.id);
                    if r.state == VaultState::Waiting && auto_fetch(size, used, None) {
                        short.push((r.item.id, size));
                    }
                }
            }
            let next = rows.iter().filter(|r| coming(r)).map(|r| r.item.id);
            Ok(Queue {
                next: next.collect(),
                left,
                short,
                picked,
            })
        })
    }

    /// What won't come from `contact` until I ask for it: too much, or it failed.
    pub fn vault_left(
        &self,
        contact: &Key,
        free: Option<u64>,
    ) -> Result<HashSet<VaultId>, StoreError> {
        Ok(self.queue(contact, free, false)?.left.into_iter().collect())
    }

    /// Items of theirs in a live folder that I took out: as if they were new.
    pub(crate) fn vault_bring_back(&self, live: &LiveId) -> Result<(), StoreError> {
        for r in self.vault_query("hidden = 1 AND mine = 0 AND gone = 0", [])? {
            if r.item.live == Some(*live) {
                self.db()
                    .execute(
                        "UPDATE vault SET hidden = 0, state = 'waiting' WHERE id = ?1",
                        [&r.item.id[..]],
                    )
                    .map_err(io)?;
            }
        }
        Ok(())
    }

    /// Goes up with every change to the vault, so sessions know when to look.
    pub fn vault_rev(&self) -> u64 {
        self.vault_rev.load(std::sync::atomic::Ordering::Acquire)
    }

    pub(crate) fn vault_touched(&self) {
        self.vault_rev
            .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
    }

    /// Adds my items for `contact`, all or none. False if that would be too many.
    pub fn vault_add(
        &self,
        contact: &Key,
        items: &[VaultItem],
        now: i64,
    ) -> Result<bool, StoreError> {
        let added = self.atomically(|| {
            let have = self.vault_mine(contact)?.len();
            if have + items.len() > MAX_VAULT_ITEMS {
                return Ok::<_, StoreError>(false);
            }
            for i in items {
                self.vault_insert(contact, true, VaultState::Local, i, now)?;
            }
            Ok(true)
        })?;
        self.vault_touched();
        Ok(added)
    }

    fn vault_insert(
        &self,
        contact: &Key,
        mine: bool,
        state: VaultState,
        i: &VaultItem,
        now: i64,
    ) -> Result<(), StoreError> {
        let json = serde_json::to_string(i).map_err(io)?;
        self.db()
            .execute(
                "INSERT INTO vault (id, contact, mine, state, seen, json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![&i.id[..], &contact[..], mine, state.as_str(), now, json],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Mine: off the list. Theirs: only my copy goes, and it stays gone.
    pub fn vault_remove(&self, id: &VaultId) -> Result<(), StoreError> {
        {
            let db = self.db();
            db.execute(
                "DELETE FROM vault WHERE id = ?1 AND (mine = 1 OR gone = 1)",
                [&id[..]],
            )
            .map_err(io)?;
            db.execute("UPDATE vault SET hidden = 1 WHERE id = ?1", [&id[..]])
                .map_err(io)?;
        }
        self.vault_touched();
        Ok(())
    }

    /// Takes in a contact's list (already checked with `valid_items`).
    pub fn vault_merge(
        &self,
        contact: &Key,
        items: &[VaultItem],
        now: i64,
    ) -> Result<VaultChange, StoreError> {
        let change = self.atomically(|| {
            let mut c = VaultChange::default();
            let listed: HashSet<VaultId> = items.iter().map(|i| i.id).collect();
            for i in items {
                let known: Option<(Key, bool, bool)> = self
                    .db()
                    .query_row(
                        "SELECT contact, mine, gone FROM vault WHERE id = ?1",
                        [&i.id[..]],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()
                    .map_err(io)?;
                match known {
                    None => {
                        self.vault_insert(contact, false, VaultState::Waiting, i, now)?;
                        c.added.push(i.id);
                    }
                    Some((k, false, true)) if k == *contact => {
                        self.db()
                            .execute("UPDATE vault SET gone = 0 WHERE id = ?1", [&i.id[..]])
                            .map_err(io)?;
                        c.changed = true;
                    }
                    // Known already, or an id that isn't theirs to use.
                    Some(_) => {}
                }
            }
            for r in self.vault_query("mine = 0 AND contact = ?1", [&contact[..]])? {
                if listed.contains(&r.item.id) || r.gone {
                    continue;
                }
                let kept = r.state == VaultState::Done && self.vault_row(&r.item.id)?.is_some();
                let sql = if kept {
                    "UPDATE vault SET gone = 1 WHERE id = ?1"
                } else {
                    c.dropped.push(r.item.id);
                    "DELETE FROM vault WHERE id = ?1"
                };
                self.db().execute(sql, [&r.item.id[..]]).map_err(io)?;
                c.changed = true;
            }
            c.changed |= !c.added.is_empty();
            Ok::<_, StoreError>(c)
        })?;
        if change.changed {
            self.vault_touched();
        }
        Ok(change)
    }

    /// False if the item is no longer here.
    pub fn vault_set_state(&self, id: &VaultId, state: VaultState) -> Result<bool, StoreError> {
        let n = self
            .db()
            .execute(
                "UPDATE vault SET state = ?2 WHERE id = ?1 AND hidden = 0 AND mine = 0",
                params![&id[..], state.as_str()],
            )
            .map_err(io)?;
        self.vault_touched();
        Ok(n == 1)
    }

    /// The contact has these. True if that's news about any of mine.
    pub fn vault_set_delivered(&self, contact: &Key, ids: &[VaultId]) -> Result<bool, StoreError> {
        self.atomically(|| {
            let mut news = 0;
            for id in ids {
                news += self
                    .db()
                    .execute(
                        "UPDATE vault SET delivered = 1
                         WHERE id = ?1 AND contact = ?2 AND mine = 1 AND delivered = 0",
                        params![&id[..], &contact[..]],
                    )
                    .map_err(io)?;
            }
            Ok(news > 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOFIA: Key = [7; 32];
    const PABLO: Key = [8; 32];

    fn store() -> Store {
        Store::open_in_memory(&[1; 32]).unwrap()
    }

    fn item(n: u8) -> VaultItem {
        VaultItem {
            id: [n; 16],
            folder: "Map/Lobby".into(),
            name: format!("part{n}.rbxl"),
            size: 10,
            hash: [n; 32],
            ts: n as i64,
            note: String::new(),
            live: None,
        }
    }

    fn shown(s: &Store) -> Vec<(u8, VaultState, bool)> {
        s.vault_rows(None)
            .unwrap()
            .iter()
            .map(|r| (r.item.id[0], r.state, r.gone))
            .collect()
    }

    #[test]
    fn names_that_could_be_paths_or_devices_are_refused() {
        for ok in [
            "map.rbxl",
            "Señal 2.png",
            ".gitignore",
            "console.log",
            "COM10",
            "a..b",
            "地図",
        ] {
            assert!(valid_name(ok), "{ok}");
        }
        for bad in [
            "",
            ".",
            "..",
            "a/b",
            "a\\b",
            "C:",
            "a:b",
            "CON",
            "con.txt",
            "Com1.log",
            "LPT¹",
            "nul .txt",
            "x.",
            "x ",
            " x",
            "a\nb",
            "a?",
            "a\"b",
            "gpj.\u{202E}exe",
        ] {
            assert!(!valid_name(bad), "{bad:?}");
        }
        assert!(!valid_name(&"x".repeat(201)));
        assert!(!valid_name(&"地".repeat(100)));
        for ok in ["", "Map", "Map/Lobby/v2", "1/2/3/4/5/6/7/8"] {
            assert!(valid_folder(ok), "{ok}");
        }
        for bad in [
            "/",
            "/Map",
            "Map/",
            "Map//x",
            "../x",
            "a/../b",
            "a\\b",
            "C:/x",
            "a/NUL",
            "1/2/3/4/5/6/7/8/9",
        ] {
            assert!(!valid_folder(bad), "{bad:?}");
        }
        assert!(!valid_folder(&"x".repeat(201)));
    }

    #[test]
    fn lists_are_checked_as_a_whole() {
        let mut many: Vec<_> = (0..=MAX_VAULT_ITEMS)
            .map(|n| VaultItem {
                id: (n as u128).to_be_bytes(),
                ..item(1)
            })
            .collect();
        assert!(!valid_items(&many));
        many.pop();
        assert!(valid_items(&many));
        assert!(!valid_items(&[item(1), item(1)]));
        for bad in [
            VaultItem {
                size: MAX_VAULT_FILE + 1,
                ..item(1)
            },
            VaultItem {
                note: "x".repeat(501),
                ..item(1)
            },
            VaultItem {
                note: "a\0".into(),
                ..item(1)
            },
            VaultItem {
                name: "..".into(),
                ..item(1)
            },
            VaultItem {
                folder: "..".into(),
                ..item(1)
            },
        ] {
            assert!(!valid_items(&[item(2), bad]));
        }
    }

    #[test]
    fn merging_keeps_what_arrived_and_forgets_the_rest() {
        use VaultState::*;
        let s = store();
        let c = s
            .vault_merge(&SOFIA, &[item(1), item(2), item(3)], 5)
            .unwrap();
        assert_eq!(c.added, [[1; 16], [2; 16], [3; 16]]);
        assert!(s.vault_set_state(&[1; 16], Done).unwrap());
        assert!(s.vault_set_state(&[2; 16], Fetching).unwrap());
        assert_eq!(s.vault_have(&SOFIA).unwrap(), [[1; 16]]);
        // The same list again changes nothing.
        let c = s
            .vault_merge(&SOFIA, &[item(1), item(2), item(3)], 6)
            .unwrap();
        assert_eq!(c, VaultChange::default());
        // She takes them all off: the one that's here stays.
        let mut c = s.vault_merge(&SOFIA, &[], 7).unwrap();
        c.dropped.sort();
        assert_eq!((c.dropped, c.changed), (vec![[2; 16], [3; 16]], true));
        assert_eq!(shown(&s), [(1, Done, true)]);
        assert!(!s.vault_merge(&SOFIA, &[], 8).unwrap().changed);
        // And back on.
        assert!(s.vault_merge(&SOFIA, &[item(1)], 9).unwrap().changed);
        assert_eq!(shown(&s), [(1, Done, false)]);
    }

    #[test]
    fn one_i_deleted_doesnt_come_back() {
        let s = store();
        s.vault_merge(&SOFIA, &[item(1), item(2)], 5).unwrap();
        s.vault_set_state(&[1; 16], VaultState::Done).unwrap();
        s.vault_remove(&[1; 16]).unwrap();
        assert!(
            !s.vault_merge(&SOFIA, &[item(1), item(2)], 6)
                .unwrap()
                .changed
        );
        assert_eq!(shown(&s), [(2, VaultState::Waiting, false)]);
        assert!(!s.vault_set_state(&[1; 16], VaultState::Done).unwrap());
        // Once it's off her list there's nothing left to remember.
        s.vault_merge(&SOFIA, &[item(2)], 7).unwrap();
        assert_eq!(
            s.vault_merge(&SOFIA, &[item(1), item(2)], 8).unwrap().added,
            [[1; 16]]
        );
    }

    #[test]
    fn nobody_can_touch_items_that_arent_theirs() {
        let s = store();
        s.vault_add(&SOFIA, &[item(1)], 5).unwrap();
        s.vault_merge(&PABLO, &[item(2)], 5).unwrap();
        let fake = |n| VaultItem {
            name: "fake".into(),
            ..item(n)
        };
        let c = s.vault_merge(&SOFIA, &[fake(1), fake(2)], 6).unwrap();
        assert!(!c.changed);
        s.vault_merge(&SOFIA, &[], 7).unwrap();
        let rows = s.vault_rows(None).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|r| r.item.name != "fake" && !r.gone));
        assert_eq!((rows[0].contact, rows[0].mine), (PABLO, false));
        assert_eq!((rows[1].contact, rows[1].mine), (SOFIA, true));
        // "I have it" only counts from the person it's for.
        assert!(!s.vault_set_delivered(&PABLO, &[[1; 16]]).unwrap());
        assert!(s.vault_set_delivered(&SOFIA, &[[1; 16]]).unwrap());
        assert!(!s.vault_set_delivered(&SOFIA, &[[1; 16]]).unwrap());
        assert!(s.vault_row(&[1; 16]).unwrap().unwrap().delivered);
        // Nor can she put an item back that Pablo took off.
        s.vault_set_state(&[2; 16], VaultState::Done).unwrap();
        s.vault_merge(&PABLO, &[], 8).unwrap();
        assert!(!s.vault_merge(&SOFIA, &[item(2)], 9).unwrap().changed);
        assert!(s.vault_row(&[2; 16]).unwrap().unwrap().gone);
    }

    #[test]
    fn mine_are_offered_only_to_their_contact_and_counted() {
        let s = store();
        assert!(s.vault_add(&SOFIA, &[item(1), item(2)], 5).unwrap());
        assert_eq!(s.vault_mine(&SOFIA).unwrap(), [item(1), item(2)]);
        assert!(s.vault_mine(&PABLO).unwrap().is_empty());
        let many: Vec<_> = (0..MAX_VAULT_ITEMS as u128 - 1)
            .map(|n| VaultItem {
                id: (n + 1000).to_be_bytes(),
                ..item(1)
            })
            .collect();
        assert!(!s.vault_add(&SOFIA, &many, 6).unwrap());
        assert_eq!(s.vault_mine(&SOFIA).unwrap().len(), 2);
        let rev = s.vault_rev();
        s.vault_remove(&[1; 16]).unwrap();
        assert_eq!(s.vault_mine(&SOFIA).unwrap(), [item(2)]);
        assert!(s.vault_rev() > rev);
    }

    #[test]
    fn files_come_by_themselves_only_within_the_limits() {
        const GB: u64 = 1024 * 1024 * 1024;
        assert!(auto_fetch(AUTO_FILE, 0, None));
        assert!(!auto_fetch(AUTO_FILE + 1, 0, None));
        assert!(auto_fetch(100, AUTO_TOTAL - 100, None));
        assert!(!auto_fetch(101, AUTO_TOTAL - 100, None));
        assert!(auto_fetch(100, 0, Some(AUTO_SPARE + 100)));
        assert!(!auto_fetch(100, 0, Some(AUTO_SPARE + 99)));

        let s = store();
        let sized = |n, size| VaultItem { size, ..item(n) };
        let list = [
            sized(1, GB),
            sized(2, GB / 4),
            sized(3, GB / 4),
            sized(4, GB / 4),
        ];
        s.vault_merge(&SOFIA, &list, 5).unwrap();
        // Room for two of the small ones beside the 5 GB to spare.
        let free = Some(AUTO_SPARE + GB / 2);
        let (next, short, picked) = s.vault_queue(&SOFIA, free).unwrap();
        assert_eq!((&next[..], picked), (&[[2; 16], [3; 16]][..], true));
        // The big one waits for a yes, not for room.
        assert_eq!(short.iter().map(|s| s.0).collect::<Vec<_>>(), [[4; 16]]);
        // Asking again doesn't count the same space twice, or pick more.
        assert_eq!(s.vault_queue(&SOFIA, free).unwrap(), (next, short, false));
        // The big one comes once I say so.
        s.vault_set_state(&[1; 16], VaultState::Fetching).unwrap();
        let q = s.vault_queue(&SOFIA, Some(0)).unwrap();
        assert_eq!((q.0, q.2), (vec![[1; 16], [2; 16], [3; 16]], false));
        assert_eq!(
            s.vault_queue(&PABLO, None).unwrap(),
            (vec![], vec![], false)
        );
        // What's still on its way counts towards the total.
        s.vault_merge(&PABLO, &[sized(5, AUTO_TOTAL)], 5).unwrap();
        s.vault_set_state(&[5; 16], VaultState::Fetching).unwrap();
        s.vault_merge(&PABLO, &[sized(5, AUTO_TOTAL), sized(6, 1)], 6)
            .unwrap();
        assert_eq!(
            s.vault_queue(&PABLO, None).unwrap(),
            (vec![[5; 16]], vec![], false)
        );
    }

    #[test]
    fn the_spare_disk_space_is_shared_by_everyone() {
        const GB: u64 = 1024 * 1024 * 1024;
        let s = store();
        let sized = |n| VaultItem {
            size: GB / 4,
            ..item(n)
        };
        s.vault_merge(&SOFIA, &[sized(1), sized(2)], 5).unwrap();
        s.vault_merge(&PABLO, &[sized(3), sized(4)], 5).unwrap();
        let free = Some(AUTO_SPARE + GB - GB / 4);
        let one = s.vault_queue(&SOFIA, free).unwrap().0;
        let two = s.vault_queue(&PABLO, free).unwrap().0;
        assert_eq!((one.len(), two.len()), (2, 1));
    }

    #[test]
    fn putting_files_in_is_all_or_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let open = |n: &str| MediaStore::open(&dir.path().join(n), &[1; 32]).unwrap();
        let (media, staged, s) = (open("vault"), open("staged"), store());
        staged.import(&[1; 16], &mut &b"one"[..]).unwrap();
        // The second was never staged.
        let e = put(&s, &media, &staged, &SOFIA, &[item(1), item(2)], 5).unwrap_err();
        assert!(matches!(e, PutError::Media(MediaError::NotFound)), "{e:?}");
        assert_eq!((media.len(&[1; 16]), shown(&s)), (None, vec![]));

        staged.import(&[1; 16], &mut &b"one"[..]).unwrap();
        put(&s, &media, &staged, &SOFIA, &[item(1)], 5).unwrap();
        assert_eq!(media.len(&[1; 16]), Some(3));

        let many: Vec<_> = (0..MAX_VAULT_ITEMS as u128)
            .map(|n| VaultItem {
                id: (n + 1000).to_be_bytes(),
                ..item(1)
            })
            .collect();
        for i in &many {
            staged.import(&i.id, &mut &b""[..]).unwrap();
        }
        let e = put(&s, &media, &staged, &SOFIA, &many, 6).unwrap_err();
        assert!(matches!(e, PutError::Full), "{e:?}");
        assert_eq!((media.len(&many[0].id), shown(&s).len()), (None, 1));
    }

    #[test]
    fn removing_a_contact_clears_their_vault() {
        let s = store();
        s.vault_add(&SOFIA, &[item(1)], 5).unwrap();
        s.vault_merge(&SOFIA, &[item(2)], 5).unwrap();
        s.vault_remove(&[2; 16]).unwrap();
        s.vault_add(&PABLO, &[item(3)], 5).unwrap();
        s.remove_contact(&SOFIA).unwrap();
        assert_eq!(shown(&s), [(3, VaultState::Local, false)]);
        // Added again, they start clean.
        assert_eq!(
            s.vault_merge(&SOFIA, &[item(2)], 6).unwrap().added,
            [[2; 16]]
        );
    }
}
