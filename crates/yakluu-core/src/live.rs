//! Live folders: a folder on someone's computer that a contact follows, or
//! changes too. This is what both sides say about it and the rules for bringing
//! them together. The files themselves are vault items; the disk is the app's.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::model::Key;
use crate::store::{io, Store, StoreError};
use crate::vault::{valid_folder, valid_name, VaultId, VaultItem, MAX_VAULT_ITEMS};

pub type LiveId = [u8; 16];

/// Live folders one person can share with one contact.
pub const MAX_LIVE: usize = 20;
pub const MAX_LIVE_NAME: usize = 60;
/// Files in one list, the deleted ones that are still remembered included.
pub const MAX_LIVE_FILES: usize = 2 * MAX_VAULT_ITEMS;
/// Files per `LiveFiles` frame, so the longest names still fit.
pub const LIVE_BATCH: usize = 200;
/// Versions of a file that stay in the vault.
pub const LIVE_VERSIONS: usize = 3;

/// One file as one side has it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Version {
    /// BLAKE3 of its bytes, or nothing if it isn't there.
    pub hash: Option<[u8; 32]>,
    /// Which edits led to it: the last one of the folder's owner, and of the other.
    pub edits: [u64; 2],
}

impl Version {
    /// This one knows every edit the other does.
    pub fn covers(&self, v: &Version) -> bool {
        self.edits[0] >= v.edits[0] && self.edits[1] >= v.edits[1]
    }

    fn with_edits_of(self, v: &Version) -> Version {
        let edits = [0, 1].map(|i| self.edits[i].max(v.edits[i]));
        Version { edits, ..self }
    }
}

/// What to do about one file, and what mine is afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing new from them, or it's theirs to sort out.
    Nothing,
    /// Mine stays, knowing about theirs.
    Note(Version),
    /// Mine becomes theirs.
    Take(Version),
    /// We both changed it: mine gets another name, and theirs takes this one.
    KeepBoth(Version),
}

/// `next` is the number of my next edit. When we both changed something, the
/// owner waits for the other to settle it, and settling is an edit: if both did
/// it, each could settle it differently and never notice.
pub fn step(owner: bool, mine: &Version, theirs: &Version, next: u64) -> Step {
    let both = theirs.with_edits_of(mine);
    let settled = |v: Version| Version {
        edits: [both.edits[0], next],
        ..v
    };
    if mine.covers(theirs) {
        Step::Nothing
    } else if mine.hash == theirs.hash {
        Step::Note(both)
    } else if theirs.covers(mine) {
        Step::Take(both)
    } else if owner {
        Step::Nothing
    } else if mine.hash.is_none() {
        // I deleted what they changed, or the other way round: the change wins.
        Step::Take(settled(*theirs))
    } else if theirs.hash.is_none() {
        Step::Note(settled(*mine))
    } else {
        Step::KeepBoth(settled(*theirs))
    }
}

/// A folder I share with a contact.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LiveOffer {
    pub id: LiveId,
    pub name: String,
    /// They may change it too.
    pub can_edit: bool,
}

/// A file in it, as its sender has it now.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LiveFile {
    /// `/`-separated, inside the folder.
    pub path: String,
    #[serde(with = "hash_hex", default)]
    pub hash: Option<[u8; 32]>,
    pub edits: [u64; 2],
    /// The vault item with its bytes, if the version is the sender's.
    #[serde(default)]
    pub item: Option<VaultId>,
}

impl LiveFile {
    pub fn version(&self) -> Version {
        Version {
            hash: self.hash,
            edits: self.edits,
        }
    }
}

mod hash_hex {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<[u8; 32]>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(h) => s.serialize_some(&hex::encode(h)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[u8; 32]>, D::Error> {
        let read = |t: String| {
            let mut h = [0; 32];
            hex::decode_to_slice(t, &mut h).map_err(D::Error::custom)?;
            Ok(h)
        };
        Option::<String>::deserialize(d)?.map(read).transpose()
    }
}

/// A live folder as it's kept here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveRow {
    pub id: LiveId,
    pub contact: Key,
    /// I share it; else they do.
    pub mine: bool,
    pub name: String,
    pub can_edit: bool,
    /// Where it is on this computer. Theirs is nowhere until I say so.
    pub root: Option<String>,
    /// When it was shared.
    pub ts: i64,
}

impl LiveRow {
    /// What I do in it is for them to see.
    pub fn sends(&self) -> bool {
        self.root.is_some() && (self.mine || self.can_edit)
    }

    /// What they do in it is for me to follow.
    pub fn follows(&self) -> bool {
        self.root.is_some() && (!self.mine || self.can_edit)
    }

    /// Where an item is inside the folder.
    pub fn path_of(&self, i: &VaultItem) -> Option<String> {
        if i.live != Some(self.id) {
            return None;
        }
        let rest = i.folder.strip_prefix(&self.name)?;
        match rest.strip_prefix('/') {
            Some(sub) => Some(format!("{sub}/{}", i.name)),
            None => rest.is_empty().then(|| i.name.clone()),
        }
    }

    /// The vault folder and name for a path inside it.
    pub fn slot(&self, path: &str) -> (String, String) {
        match path.rsplit_once('/') {
            Some((sub, name)) => (format!("{}/{sub}", self.name), name.into()),
            None => (self.name.clone(), path.into()),
        }
    }
}

/// A file as it was last seen on the disk here.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveState {
    pub version: Version,
    pub item: Option<VaultId>,
    pub size: u64,
    /// Changes when the file does; only ever compared.
    pub mtime: i64,
}

/// Files and folders that stay out, in both directions: hidden ones (keys, `.git`),
/// what tools leave behind, and files that are still being written.
pub fn ignored(name: &str) -> bool {
    let n = name.to_lowercase();
    n.starts_with('.')
        || n.starts_with("~$")
        || n.ends_with('~')
        || matches!(n.as_str(), "node_modules" | "thumbs.db" | "desktop.ini")
        || n == "autorun.inf"
        || [
            ".tmp",
            ".part",
            ".partial",
            ".crdownload",
            ".download",
            ".swp",
        ]
        .iter()
        .chain(&[".rbxl.lock", ".rbxlx.lock"])
        .any(|e| n.ends_with(e))
}

/// A path both computers can keep, inside a live folder called `name`.
pub fn valid_path(name: &str, path: &str) -> bool {
    let (folder, file) = match path.rsplit_once('/') {
        Some((sub, file)) => (format!("{name}/{sub}"), file),
        None => (name.to_string(), path),
    };
    valid_folder(&folder) && valid_name(file) && !path.split('/').any(ignored)
}

pub fn valid_live_name(name: &str) -> bool {
    name.chars().count() <= MAX_LIVE_NAME
        && valid_folder(name)
        && !name.is_empty()
        && !name.contains('/')
        && !ignored(name)
}

pub fn valid_offers(offers: &[LiveOffer]) -> bool {
    let mut ids = HashSet::new();
    offers.len() <= MAX_LIVE
        && offers
            .iter()
            .all(|o| valid_live_name(&o.name) && ids.insert(o.id))
}

/// Edits are counted one by one, so anything near this is made up.
const MAX_EDITS: u64 = 1 << 50;

fn valid_files(name: &str, files: &[LiveFile]) -> bool {
    let mut paths = HashSet::new();
    files.len() <= MAX_LIVE_FILES
        && files.iter().all(|f| {
            valid_path(name, &f.path)
                && f.edits.iter().all(|n| *n < MAX_EDITS)
                && paths.insert(&f.path)
        })
}

/// Version 10. `live.theirs`: the contact's latest list.
pub(crate) const SCHEMA_V10: &str = "
CREATE TABLE IF NOT EXISTS live (
    id BLOB PRIMARY KEY, contact BLOB NOT NULL, mine INTEGER NOT NULL, name TEXT NOT NULL,
    can_edit INTEGER NOT NULL, root TEXT, ts INTEGER NOT NULL,
    clock INTEGER NOT NULL DEFAULT 0, theirs TEXT NOT NULL DEFAULT '[]');
CREATE TABLE IF NOT EXISTS live_files (
    live BLOB NOT NULL, path TEXT NOT NULL, hash BLOB, owner_edits INTEGER NOT NULL,
    other_edits INTEGER NOT NULL, item BLOB, size INTEGER NOT NULL, mtime INTEGER NOT NULL,
    PRIMARY KEY (live, path)) WITHOUT ROWID;
PRAGMA user_version = 10;
";

#[derive(Debug, thiserror::Error)]
pub enum LiveError {
    #[error("You already share {MAX_LIVE} folders with them. Stop sharing one first.")]
    TooMany,
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl Store {
    fn live_query(
        &self,
        filter: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<LiveRow>, StoreError> {
        let db = self.db();
        let sql = format!(
            "SELECT id, contact, mine, name, can_edit, root, ts FROM live
             WHERE {filter} ORDER BY ts, rowid"
        );
        let mut q = db.prepare(&sql).map_err(io)?;
        let row = |r: &rusqlite::Row| {
            Ok(LiveRow {
                id: r.get(0)?,
                contact: r.get(1)?,
                mine: r.get(2)?,
                name: r.get(3)?,
                can_edit: r.get(4)?,
                root: r.get(5)?,
                ts: r.get(6)?,
            })
        };
        let rows = q.query_map(args, row).map_err(io)?;
        rows.map(|r| r.map_err(io)).collect()
    }

    /// Every live folder, mine and theirs, oldest first.
    pub fn live_rows(&self) -> Result<Vec<LiveRow>, StoreError> {
        self.live_query("1", [])
    }

    pub fn live_row(&self, id: &LiveId) -> Result<Option<LiveRow>, StoreError> {
        Ok(self.live_query("id = ?1", [&id[..]])?.pop())
    }

    /// The folders I share with `contact`.
    pub fn live_offers(&self, contact: &Key) -> Result<Vec<LiveOffer>, StoreError> {
        let rows = self.live_query("mine = 1 AND contact = ?1", [&contact[..]])?;
        let offer = |r: LiveRow| LiveOffer {
            id: r.id,
            name: r.name,
            can_edit: r.can_edit,
        };
        Ok(rows.into_iter().map(offer).collect())
    }

    fn live_insert(&self, r: &LiveRow) -> Result<(), StoreError> {
        self.db()
            .execute(
                "INSERT INTO live (id, contact, mine, name, can_edit, root, ts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    &r.id[..],
                    &r.contact[..],
                    r.mine,
                    r.name,
                    r.can_edit,
                    r.root,
                    r.ts
                ],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Starts sharing a folder of mine.
    pub fn live_share(&self, row: &LiveRow) -> Result<(), LiveError> {
        self.atomically(|| {
            if self.live_offers(&row.contact)?.len() >= MAX_LIVE {
                return Err(LiveError::TooMany);
            }
            Ok(self.live_insert(row)?)
        })?;
        self.vault_touched();
        Ok(())
    }

    /// Whether they may change a folder of mine.
    pub fn live_set_edit(&self, id: &LiveId, can_edit: bool) -> Result<(), StoreError> {
        self.db()
            .execute(
                "UPDATE live SET can_edit = ?2 WHERE id = ?1 AND mine = 1",
                params![&id[..], can_edit],
            )
            .map_err(io)?;
        self.vault_touched();
        Ok(())
    }

    /// Keeps a folder of theirs at `root` here, from nothing, or stops keeping it.
    /// What's on the disk is the caller's.
    pub fn live_set_root(&self, id: &LiveId, root: Option<&str>) -> Result<(), StoreError> {
        self.atomically(|| {
            self.live_forget_mine(id)?;
            let db = self.db();
            db.execute("DELETE FROM live_files WHERE live = ?1", [&id[..]])
                .map_err(io)?;
            db.execute(
                "UPDATE live SET root = ?2 WHERE id = ?1 AND mine = 0",
                params![&id[..], root],
            )
            .map_err(io)?;
            Ok::<_, StoreError>(())
        })?;
        self.vault_touched();
        Ok(())
    }

    /// Takes my versions of its files off my list.
    fn live_forget_mine(&self, id: &LiveId) -> Result<(), StoreError> {
        let Some(row) = self.live_row(id)? else {
            return Ok(());
        };
        for i in self.vault_mine(&row.contact)? {
            if i.live == Some(*id) {
                self.vault_remove(&i.id)?;
            }
        }
        Ok(())
    }

    /// Forgets a live folder. Copies that arrived from it stay in the vault.
    pub fn live_remove(&self, id: &LiveId) -> Result<(), StoreError> {
        self.atomically(|| {
            self.live_forget_mine(id)?;
            let db = self.db();
            db.execute("DELETE FROM live_files WHERE live = ?1", [&id[..]])
                .map_err(io)?;
            db.execute("DELETE FROM live WHERE id = ?1", [&id[..]])
                .map_err(io)?;
            Ok::<_, StoreError>(())
        })?;
        self.vault_touched();
        Ok(())
    }

    /// Takes in the folders a contact shares with me (already checked with
    /// `valid_offers`). Returns how many are new, and whether anything changed.
    pub fn live_merge(
        &self,
        contact: &Key,
        offers: &[LiveOffer],
        now: i64,
    ) -> Result<(u32, bool), StoreError> {
        let have = self.live_query("mine = 0 AND contact = ?1", [&contact[..]])?;
        let (mut new, mut changed) = (0, false);
        for o in offers {
            match have.iter().find(|r| r.id == o.id) {
                Some(r) if r.can_edit != o.can_edit => {
                    self.db()
                        .execute(
                            "UPDATE live SET can_edit = ?2 WHERE id = ?1",
                            params![&o.id[..], o.can_edit],
                        )
                        .map_err(io)?;
                    changed = true;
                }
                Some(_) => {}
                // An id that isn't theirs to use.
                None if self.live_row(&o.id)?.is_some() => {}
                None => {
                    self.live_insert(&LiveRow {
                        id: o.id,
                        contact: *contact,
                        mine: false,
                        name: o.name.clone(),
                        can_edit: o.can_edit,
                        root: None,
                        ts: now,
                    })?;
                    new += 1;
                }
            }
        }
        for r in have {
            if !offers.iter().any(|o| o.id == r.id) {
                self.live_remove(&r.id)?;
                changed = true;
            }
        }
        changed |= new > 0;
        if changed {
            self.vault_touched();
        }
        Ok((new, changed))
    }

    /// What a contact has in a folder we share. Dropped if it isn't one, if they
    /// may only look, or if anything in it is off. True if that's news.
    pub fn live_set_theirs(
        &self,
        contact: &Key,
        id: &LiveId,
        files: &[LiveFile],
    ) -> Result<bool, StoreError> {
        let row = self.live_row(id)?.filter(|r| r.contact == *contact);
        let Some(row) = row.filter(|r| !r.mine || r.can_edit) else {
            return Ok(false);
        };
        if !valid_files(&row.name, files) {
            return Ok(false);
        }
        let json = serde_json::to_string(files).map_err(io)?;
        let n = self
            .db()
            .execute(
                "UPDATE live SET theirs = ?2 WHERE id = ?1 AND theirs <> ?2",
                params![&id[..], json],
            )
            .map_err(io)?;
        Ok(n > 0)
    }

    /// What they last said they have in it. Nothing counts from someone who may
    /// only look, whatever they said when they could edit.
    pub fn live_theirs(&self, id: &LiveId) -> Result<BTreeMap<String, LiveFile>, StoreError> {
        let json: Option<String> = self
            .db()
            .query_row(
                "SELECT theirs FROM live WHERE id = ?1 AND (mine = 0 OR can_edit = 1)",
                [&id[..]],
                |r| r.get(0),
            )
            .optional()
            .map_err(io)?;
        let files: Vec<LiveFile> =
            serde_json::from_str(&json.unwrap_or("[]".into())).map_err(io)?;
        Ok(files.into_iter().map(|f| (f.path.clone(), f)).collect())
    }

    /// The folder's files as they were last seen here, deleted ones included.
    pub fn live_files(&self, id: &LiveId) -> Result<BTreeMap<String, LiveState>, StoreError> {
        let db = self.db();
        let mut q = db
            .prepare(
                "SELECT path, hash, owner_edits, other_edits, item, size, mtime
                 FROM live_files WHERE live = ?1",
            )
            .map_err(io)?;
        let row = |r: &rusqlite::Row| {
            let state = LiveState {
                version: Version {
                    hash: r.get(1)?,
                    edits: [r.get::<_, i64>(2)? as u64, r.get::<_, i64>(3)? as u64],
                },
                item: r.get(4)?,
                size: r.get::<_, i64>(5)? as u64,
                mtime: r.get(6)?,
            };
            Ok((r.get(0)?, state))
        };
        let rows = q.query_map([&id[..]], row).map_err(io)?;
        rows.map(|r| r.map_err(io)).collect()
    }

    /// Remembers a file as it is now, or with None that there never was one.
    pub fn live_put(
        &self,
        id: &LiveId,
        path: &str,
        state: Option<&LiveState>,
    ) -> Result<(), StoreError> {
        {
            let db = self.db();
            match state {
                Some(s) => db.execute(
                    "INSERT OR REPLACE INTO live_files
                     (live, path, hash, owner_edits, other_edits, item, size, mtime)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        &id[..],
                        path,
                        s.version.hash,
                        s.version.edits[0] as i64,
                        s.version.edits[1] as i64,
                        s.item,
                        s.size as i64,
                        s.mtime
                    ],
                ),
                None => db.execute(
                    "DELETE FROM live_files WHERE live = ?1 AND path = ?2",
                    params![&id[..], path],
                ),
            }
            .map_err(io)?;
        }
        self.vault_touched();
        Ok(())
    }

    /// The number of my next edit in a folder. No number is given out twice.
    pub fn live_next(&self, id: &LiveId) -> Result<u64, StoreError> {
        self.db()
            .query_row(
                "UPDATE live SET clock = clock + 1 WHERE id = ?1 RETURNING clock",
                [&id[..]],
                |r| r.get::<_, i64>(0),
            )
            .map(|n| n as u64)
            .map_err(io)
    }

    /// What I say to `contact` about each folder we share.
    pub fn live_lists(&self, contact: &Key) -> Result<Vec<(LiveId, Vec<LiveFile>)>, StoreError> {
        let rows = self.live_query("contact = ?1", [&contact[..]])?;
        let mut out = Vec::new();
        for r in rows.iter().filter(|r| r.sends()) {
            let files = self
                .live_files(&r.id)?
                .into_iter()
                .map(|(path, s)| LiveFile {
                    path,
                    hash: s.version.hash,
                    edits: s.version.edits,
                    item: s.item,
                });
            out.push((r.id, files.collect()));
        }
        Ok(out)
    }

    /// Clears out old versions of a folder's files: mine that were deleted, were
    /// replaced before they went, or are more than `keep` back, and theirs that
    /// they took off and I have something newer than, or that aren't needed
    /// because the folder is here. True if there were any.
    pub fn live_prune(&self, row: &LiveRow, keep: usize) -> Result<bool, StoreError> {
        let files = self.live_files(&row.id)?;
        let mut newer: HashMap<String, usize> = HashMap::new();
        let mut mine: HashMap<String, usize> = HashMap::new();
        let mut old = Vec::new();
        for r in self.vault_rows(Some(&row.contact))? {
            let Some(path) = row.path_of(&r.item) else {
                continue;
            };
            let state = files.get(&path);
            let newer = newer.entry(path.clone()).or_default();
            let drop = if r.mine {
                let nth = mine.entry(path).or_default();
                let current = state.is_some_and(|s| s.item == Some(r.item.id));
                let deleted = state.is_none_or(|s| s.version.hash.is_none());
                let drop = deleted || *nth >= keep || (*newer > 0 && !r.delivered);
                let drop = drop && !current;
                *nth += usize::from(!drop);
                drop
            } else {
                r.gone && (*newer > 0 || row.root.is_some())
            };
            *newer += 1;
            if drop {
                old.push(r.item.id);
            }
        }
        for id in &old {
            self.vault_remove(id)?;
        }
        Ok(!old.is_empty())
    }
}

/// True if one of these folders is in the other, or they're the same.
pub fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::VaultState;
    use std::collections::VecDeque;

    fn v(hash: u8, owner: u64, other: u64) -> Version {
        Version {
            hash: (hash > 0).then_some([hash; 32]),
            edits: [owner, other],
        }
    }

    #[test]
    fn a_change_on_one_side_is_taken_by_the_other() {
        use Step::*;
        for owner in [true, false] {
            // New, changed, and gone.
            assert_eq!(step(owner, &v(0, 0, 0), &v(1, 1, 0), 9), Take(v(1, 1, 0)));
            assert_eq!(step(owner, &v(1, 1, 0), &v(2, 1, 1), 9), Take(v(2, 1, 1)));
            assert_eq!(step(owner, &v(1, 1, 0), &v(0, 2, 0), 9), Take(v(0, 2, 0)));
            // Mine is the newer one, and the other way round it's nothing.
            assert_eq!(step(owner, &v(1, 1, 0), &v(0, 0, 0), 9), Nothing);
            assert_eq!(step(owner, &v(2, 3, 1), &v(1, 1, 1), 9), Nothing);
            assert_eq!(step(owner, &v(0, 3, 1), &v(1, 1, 1), 9), Nothing);
            // The same on both.
            assert_eq!(step(owner, &v(1, 1, 0), &v(1, 0, 1), 9), Note(v(1, 1, 1)));
            assert_eq!(step(owner, &v(1, 1, 1), &v(1, 1, 1), 9), Nothing);
        }
    }

    #[test]
    fn when_both_changed_it_nothing_is_lost() {
        use Step::*;
        assert_eq!(step(true, &v(2, 2, 0), &v(3, 1, 2), 9), Nothing);
        assert_eq!(
            step(false, &v(3, 1, 2), &v(2, 2, 0), 9),
            KeepBoth(v(2, 2, 9))
        );
        // A change wins from a deletion, whoever did which.
        assert_eq!(step(false, &v(2, 1, 2), &v(0, 2, 0), 9), Note(v(2, 2, 9)));
        assert_eq!(step(false, &v(0, 1, 2), &v(2, 2, 0), 9), Take(v(2, 2, 9)));
        assert_eq!(step(true, &v(2, 2, 0), &v(0, 1, 2), 9), Nothing);
        assert_eq!(step(true, &v(0, 2, 0), &v(2, 1, 2), 9), Nothing);
    }

    type List = BTreeMap<u32, Version>;

    /// One side of a folder.
    #[derive(Default)]
    struct Side {
        files: List,
        theirs: List,
        clock: u64,
    }

    impl Side {
        fn edit(&mut self, me: usize, path: u32, hash: u8) {
            let f = self.files.entry(path).or_default();
            let hash = v(hash, 0, 0).hash;
            if f.hash != hash {
                self.clock += 1;
                f.hash = hash;
                f.edits[me] = self.clock;
            }
        }

        /// One round over every file, as the app does it.
        fn round(&mut self, me: usize, names: &mut u32) {
            let paths: Vec<u32> = self
                .files
                .keys()
                .chain(self.theirs.keys())
                .copied()
                .collect();
            for p in paths {
                let mine = self.files.get(&p).copied().unwrap_or_default();
                let theirs = self.theirs.get(&p).copied().unwrap_or_default();
                let now = match step(me == 0, &mine, &theirs, self.clock + 1) {
                    Step::Nothing => mine,
                    Step::Note(v) | Step::Take(v) => v,
                    Step::KeepBoth(v) => {
                        self.clock += 1;
                        *names += 1;
                        self.edit(me, 1000 + *names, mine.hash.unwrap()[0]);
                        v
                    }
                };
                self.clock = self.clock.max(now.edits[me]);
                self.files.insert(p, now);
                if now.hash.is_none() && theirs.hash.is_none() {
                    self.files.remove(&p);
                }
            }
        }

        fn shown(&self) -> Vec<(u32, u8)> {
            let there = self.files.iter();
            there.filter_map(|(p, f)| Some((*p, f.hash?[0]))).collect()
        }
    }

    /// Whatever the order of edits and lists, both end up with the same files.
    #[test]
    fn both_sides_always_end_up_the_same() {
        let mut seed = 7u64;
        let mut rnd = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for run in 0..20_000 {
            let mut sides = [Side::default(), Side::default()];
            let mut lines: [VecDeque<List>; 2] = Default::default();
            let mut names = 0;
            for _ in 0..40 {
                let me = rnd(2) as usize;
                match rnd(5) {
                    // Few contents, so old ones come back.
                    0 | 1 => sides[me].edit(me, rnd(2) as u32, rnd(4) as u8),
                    2 => lines[me].push_back(sides[me].files.clone()),
                    3 => {
                        if let Some(l) = lines[1 - me].pop_front() {
                            sides[me].theirs = l;
                        }
                    }
                    _ => sides[me].round(me, &mut names),
                }
            }
            // Everyone stops typing, and the lists catch up.
            for _ in 0..6 {
                for me in 0..2 {
                    sides[1 - me].theirs = sides[me].files.clone();
                    sides[1 - me].round(1 - me, &mut names);
                }
            }
            assert_eq!(sides[0].shown(), sides[1].shown(), "run {run}");
        }
    }

    /// The last thing someone typed is still there, unless the other one saw it
    /// and changed it.
    #[test]
    fn edits_made_apart_all_survive() {
        for (a, b) in [(1, 2), (1, 0), (0, 2)] {
            let mut sides = [Side::default(), Side::default()];
            let mut names = 0;
            sides[0].edit(0, 5, 3);
            for me in [1, 0, 1, 0] {
                sides[me].theirs = sides[1 - me].files.clone();
                sides[me].round(me, &mut names);
            }
            sides[0].edit(0, 5, a);
            sides[1].edit(1, 5, b);
            for me in [1, 0, 1, 0, 1, 0] {
                sides[me].theirs = sides[1 - me].files.clone();
                sides[me].round(me, &mut names);
            }
            let have: Vec<u8> = sides[0].shown().iter().map(|f| f.1).collect();
            let typed: Vec<u8> = [a, b].into_iter().filter(|h| *h > 0).collect();
            assert_eq!(have, typed);
            assert_eq!(sides[0].shown(), sides[1].shown());
        }
    }

    const SOFIA: Key = [7; 32];
    const PABLO: Key = [8; 32];

    fn store() -> Store {
        Store::open_in_memory(&[1; 32]).unwrap()
    }

    fn mine(n: u8, can_edit: bool) -> LiveRow {
        LiveRow {
            id: [n; 16],
            contact: SOFIA,
            mine: true,
            name: "Lobby".into(),
            can_edit,
            root: Some("/games/Lobby".into()),
            ts: n as i64,
        }
    }

    fn offer(n: u8, can_edit: bool) -> LiveOffer {
        LiveOffer {
            id: [n; 16],
            name: "Lobby".into(),
            can_edit,
        }
    }

    fn file(path: &str, hash: u8) -> LiveFile {
        LiveFile {
            path: path.into(),
            hash: v(hash, 0, 0).hash,
            edits: [1, 0],
            item: None,
        }
    }

    fn item(n: u8, live: u8, folder: &str, name: &str) -> VaultItem {
        VaultItem {
            id: [n; 16],
            folder: folder.into(),
            name: name.into(),
            size: 10,
            hash: [n; 32],
            ts: n as i64,
            note: String::new(),
            live: Some([live; 16]),
        }
    }

    #[test]
    fn secrets_and_leftovers_stay_out_both_ways() {
        for ok in [
            "map.rbxl",
            "src/main.luau",
            "a/b/c.txt",
            "Cargo.lock",
            "part.png",
        ] {
            assert!(valid_path("Lobby", ok), "{ok}");
        }
        for bad in [
            ".env",
            "src/.env.local",
            ".git/hooks/pre-commit",
            "web/node_modules/x/index.js",
            "~$plan.docx",
            "map.rbxl.lock",
            "video.mp4.part",
            "x/Desktop.ini",
            "../up.txt",
            "/etc/passwd",
            "a//b",
            "a\\b",
            "con.txt",
            "",
            "1/2/3/4/5/6/7/8/too-deep.txt",
        ] {
            assert!(!valid_path("Lobby", bad), "{bad:?}");
        }
        assert!(valid_live_name("Señal 2"));
        for bad in ["", "a/b", "..", ".ssh", "node_modules", &"x".repeat(61)] {
            assert!(!valid_live_name(bad), "{bad:?}");
        }
        assert!(valid_offers(&[offer(1, true), offer(2, false)]));
        assert!(!valid_offers(&[offer(1, true), offer(1, false)]));
        let many: Vec<_> = (0..=MAX_LIVE as u8).map(|n| offer(n, true)).collect();
        assert!(!valid_offers(&many));
    }

    #[test]
    fn folders_come_change_and_go() {
        let s = store();
        assert_eq!(
            s.live_merge(&SOFIA, &[offer(1, false)], 5).unwrap(),
            (1, true)
        );
        assert_eq!(
            s.live_merge(&SOFIA, &[offer(1, false)], 6).unwrap(),
            (0, false)
        );
        assert_eq!(
            s.live_merge(&SOFIA, &[offer(1, true)], 7).unwrap(),
            (0, true)
        );
        let r = s.live_row(&[1; 16]).unwrap().unwrap();
        assert_eq!((r.mine, r.can_edit, r.root, r.ts), (false, true, None, 5));
        // Someone else can't take it over by using its id.
        assert_eq!(
            s.live_merge(&PABLO, &[offer(1, false)], 8).unwrap(),
            (0, false)
        );
        assert!(!s
            .live_set_theirs(&PABLO, &[1; 16], &[file("a", 1)])
            .unwrap());
        assert_eq!(s.live_merge(&PABLO, &[], 9).unwrap(), (0, false));
        assert_eq!(s.live_rows().unwrap().len(), 1);
        assert_eq!(s.live_merge(&SOFIA, &[], 9).unwrap(), (0, true));
        assert_eq!(s.live_rows().unwrap(), []);

        for n in 0..MAX_LIVE as u8 {
            s.live_share(&mine(n, false)).unwrap();
        }
        let e = s.live_share(&mine(99, false)).unwrap_err();
        assert!(matches!(e, LiveError::TooMany));
        s.remove_contact(&SOFIA).unwrap();
        assert_eq!(s.live_rows().unwrap(), []);
    }

    #[test]
    fn someone_who_may_only_look_changes_nothing() {
        let s = store();
        s.live_share(&mine(1, false)).unwrap();
        let id = [1; 16];
        let list = [file("a.txt", 1)];
        assert!(!s.live_set_theirs(&SOFIA, &id, &list).unwrap());
        assert!(s.live_theirs(&id).unwrap().is_empty());
        s.live_set_edit(&id, true).unwrap();
        assert!(s.live_set_theirs(&SOFIA, &id, &list).unwrap());
        assert!(!s.live_set_theirs(&SOFIA, &id, &list).unwrap());
        assert_eq!(s.live_theirs(&id).unwrap()["a.txt"], list[0]);
        // A list with anything wrong in it is dropped whole.
        for bad in [
            vec![file("a.txt", 2), file("../b", 1)],
            vec![file("a.txt", 2), file("a.txt", 3)],
            vec![LiveFile {
                edits: [u64::MAX, 0],
                ..file("a.txt", 2)
            }],
        ] {
            assert!(!s.live_set_theirs(&SOFIA, &id, &bad).unwrap());
        }
        assert_eq!(s.live_theirs(&id).unwrap()["a.txt"], list[0]);
        // Taken back: what they said no longer counts.
        s.live_set_edit(&id, false).unwrap();
        assert!(s.live_theirs(&id).unwrap().is_empty());
    }

    #[test]
    fn i_only_list_what_is_mine_to_send() {
        let s = store();
        let id = [1; 16];
        s.live_merge(&SOFIA, &[offer(1, false)], 5).unwrap();
        let state = LiveState {
            version: v(1, 1, 0),
            item: None,
            size: 3,
            mtime: 4,
        };
        s.live_set_root(&id, Some("/here")).unwrap();
        s.live_put(&id, "a.txt", Some(&state)).unwrap();
        assert_eq!(s.live_files(&id).unwrap()["a.txt"], state);
        assert_eq!(s.live_lists(&SOFIA).unwrap(), []);
        s.live_merge(&SOFIA, &[offer(1, true)], 5).unwrap();
        let lists = s.live_lists(&SOFIA).unwrap();
        assert_eq!(lists, [(id, vec![file("a.txt", 1)])]);
        assert_eq!(
            (s.live_next(&id).unwrap(), s.live_next(&id).unwrap()),
            (1, 2)
        );
        // No longer kept here: nothing remembered, so nothing looks deleted later.
        s.live_set_root(&id, None).unwrap();
        assert!(s.live_files(&id).unwrap().is_empty());
        assert_eq!(s.live_lists(&SOFIA).unwrap(), []);
    }

    #[test]
    fn old_versions_make_room() {
        let s = store();
        let row = mine(1, true);
        s.live_share(&row).unwrap();
        let add = |n, path: &str| {
            let (folder, name) = row.slot(path);
            let i = item(n, 1, &folder, &name);
            assert_eq!(row.path_of(&i).as_deref(), Some(path));
            s.vault_add(&SOFIA, &[i], n as i64).unwrap();
        };
        let now = |path: &str, n: u8| {
            let state = LiveState {
                version: v(n, 1, 0),
                item: (n > 0).then_some([n; 16]),
                ..Default::default()
            };
            s.live_put(&row.id, path, Some(&state)).unwrap();
        };
        let left = || -> Vec<u8> {
            let items = s.vault_mine(&SOFIA).unwrap();
            items.iter().map(|i| i.id[0]).collect()
        };
        for n in 1..=5 {
            add(n, "sub/a.txt");
        }
        add(6, "b.txt");
        add(7, "gone.txt");
        now("sub/a.txt", 5);
        now("b.txt", 6);
        now("gone.txt", 0);
        s.vault_set_delivered(&SOFIA, &[[1; 16], [2; 16], [3; 16]])
            .unwrap();
        assert!(s.live_prune(&row, 3).unwrap());
        // 4 never went and never needs to; 7 was deleted.
        assert_eq!(left(), [2, 3, 5, 6]);
        assert!(s.live_prune(&row, 1).unwrap());
        assert_eq!(left(), [5, 6]);
        assert!(!s.live_prune(&row, 1).unwrap());
        s.live_remove(&row.id).unwrap();
        assert!(left().is_empty());
    }

    #[test]
    fn their_old_versions_go_only_when_there_is_a_newer_one() {
        let s = store();
        s.live_merge(&SOFIA, &[offer(1, false)], 1).unwrap();
        let old = [
            item(1, 1, "Lobby", "a.txt"),
            item(2, 1, "Lobby", "gone.txt"),
        ];
        s.vault_merge(&SOFIA, &old, 1).unwrap();
        for i in &old {
            s.vault_set_state(&i.id, VaultState::Done).unwrap();
        }
        let new = [item(3, 1, "Lobby", "a.txt")];
        s.vault_merge(&SOFIA, &new, 2).unwrap();
        let left = || -> Vec<u8> {
            let rows = s.vault_rows(None).unwrap();
            rows.iter().map(|r| r.item.id[0]).collect()
        };
        let row = |s: &Store| s.live_row(&[1; 16]).unwrap().unwrap();
        assert!(s.live_prune(&row(&s), 3).unwrap());
        // The file they deleted: this is my only copy.
        assert_eq!(left(), [3, 2]);
        s.live_set_root(&[1; 16], Some("/here")).unwrap();
        assert!(s.live_prune(&row(&s), 3).unwrap());
        assert_eq!(left(), [3]);
    }
}
