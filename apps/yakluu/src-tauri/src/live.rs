//! Live folders on this computer's disk: noticing what changed in them, and
//! putting in what the other side changed. The rules are in the core.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use yakluu_core::live::{
    ignored, overlaps, step, valid_live_name, valid_path, Act, LiveFile, LiveId, LiveRow,
    LiveState, Step, Version, LIVE_VERSIONS,
};
use yakluu_core::media::{MediaError, CHUNK};
use yakluu_core::now_ms;
use yakluu_core::vault::{
    self, valid_name, PutError, VaultId, VaultItem, VaultRow, VaultState, MAX_VAULT_FILE,
    MAX_VAULT_ITEMS,
};

use crate::commands::{blocking, id_from_hex, key_from_hex};
use crate::core::{AppCore, Running, UiEventView};
use crate::vault::{file_name, free_space, portable, unused, SPARE};

/// How often the folders are looked at.
pub const EVERY: Duration = Duration::from_secs(2);
/// A file that's open in another app isn't written out again at every look.
const AGAIN: Duration = Duration::from_secs(20);
/// Files and folders looked at before giving up on one: a whole disk, not a project.
const MAX_ENTRIES: usize = 20_000;
/// Half-written files, in the folder itself so the last step is only a rename.
const PART: &str = ".yakluu-";

/// Puts a file in the Trash or Recycle Bin.
pub type Bin = dyn Fn(&Path) -> Result<(), String>;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct LiveView {
    pub id: String,
    pub contact: String,
    pub mine: bool,
    pub name: String,
    pub can_edit: bool,
    /// Where it is on this computer.
    pub root: Option<String>,
    pub ts: i64,
    /// They stopped sharing it; the folder here is what's left.
    pub ended: bool,
    /// Theirs, and new since the vault was last looked at.
    pub fresh: bool,
    #[serde(flatten)]
    pub status: Status,
}

/// How the last look at a folder went.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub problem: Option<String>,
    /// Files that can't be shared: too big, links, or names Windows can't keep.
    pub left_out: Vec<String>,
    /// Files of theirs that aren't in the folder here yet.
    pub waiting: usize,
    /// Vault items for it that won't come until they're asked for: too much, or
    /// the download failed.
    pub stuck: Vec<String>,
    /// I may edit now, and changed something before that: mine to send or not.
    pub held: bool,
}

/// What's remembered between looks. Not saved: the first look after a start
/// only takes note.
#[derive(Default)]
struct Look {
    seen: BTreeMap<String, Found>,
    missing: HashSet<String>,
    /// Files that couldn't be replaced, and when to try again.
    later: HashMap<String, Instant>,
}

#[derive(Default)]
pub struct Live {
    /// Held while folders are looked at or changed.
    turn: Mutex<HashMap<LiveId, Look>>,
    status: Mutex<HashMap<LiveId, Status>>,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

// ---- The disk ----

/// How a file looks without reading it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Found {
    size: u64,
    mtime: i64,
}

impl Found {
    fn of(m: &std::fs::Metadata) -> Found {
        let t = m.modified().ok();
        let t = t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
        Found {
            size: m.len(),
            mtime: t.map_or(0, |t| t.as_nanos() as i64),
        }
    }

    /// A real file at `path`, not a link to one.
    fn at(path: &Path) -> Option<Found> {
        let m = std::fs::symlink_metadata(path).ok()?;
        m.is_file().then(|| Found::of(&m))
    }

    fn is(&self, s: &LiveState) -> bool {
        s.version.hash.is_some() && s.size == self.size && s.mtime == self.mtime
    }
}

#[derive(Default)]
struct Scan {
    files: BTreeMap<String, Found>,
    left_out: Vec<String>,
    /// Files the system took off this disk to make room, but still has.
    away: Vec<String>,
    /// What an interrupted write left behind.
    parts: Vec<PathBuf>,
    entries: usize,
}

/// Everything in the folder that can be shared. Any doubt is an error: a folder
/// that can't be read must never look like one where everything was deleted.
fn scan(root: &Path, name: &str) -> Result<Scan, String> {
    if !root.is_dir() {
        return Err("The folder isn't there. Was it moved, or is its disk unplugged?".into());
    }
    let mut out = Scan::default();
    scan_dir(root, name, "", &mut out)?;
    Ok(out)
}

fn scan_dir(dir: &Path, name: &str, inside: &str, out: &mut Scan) -> Result<(), String> {
    let unreadable = |_| match inside {
        "" => "The folder can't be read.".to_string(),
        _ => format!("“{inside}” can't be read."),
    };
    for e in std::fs::read_dir(dir).map_err(unreadable)? {
        let e = e.map_err(unreadable)?;
        let raw = e.file_name().to_string_lossy().into_owned();
        if inside.is_empty() && raw.starts_with(PART) {
            out.parts.push(e.path());
        }
        let at = |name: &str| match inside {
            "" => name.to_string(),
            _ => format!("{inside}/{name}"),
        };
        if let Some(name) = in_icloud(&raw) {
            out.away.push(at(name));
        }
        if ignored(&raw) {
            continue;
        }
        out.entries += 1;
        let path = at(&raw);
        // Gone again already: the next look decides.
        let m = match e.metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            m => m.map_err(unreadable)?,
        };
        let ok = valid_path(name, &path) && e.file_name().to_str().is_some();
        if m.is_dir() && ok {
            scan_dir(&e.path(), name, &path, out)?;
        } else if m.is_file() && ok && m.len() <= MAX_VAULT_FILE {
            out.files.insert(path, Found::of(&m));
        } else {
            out.left_out.push(path);
        }
        if out.entries > MAX_ENTRIES || out.files.len() > MAX_VAULT_ITEMS {
            return Err(format!(
                "There are more than {MAX_VAULT_ITEMS} files in it, so it isn't kept up to date. Share a smaller folder."
            ));
        }
    }
    Ok(())
}

/// `map.rbxl` for `.map.rbxl.icloud`, which is all a Mac short of space leaves of it.
fn in_icloud(name: &str) -> Option<&str> {
    let name = name.strip_prefix('.')?.strip_suffix(".icloud")?;
    (!name.is_empty()).then_some(name)
}

fn hash_file(path: &Path) -> std::io::Result<[u8; 32]> {
    let mut h = blake3::Hasher::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut h)?;
    Ok(*h.finalize().as_bytes())
}

fn on_disk(root: &Path, path: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    p.extend(path.split('/'));
    p
}

/// What the folder `name` in `dir` is really called. Macs and Windows also open
/// it with other capitals, and Windows with a short name.
#[cfg(unix)]
fn real_name(dir: &Path, name: &str) -> std::io::Result<String> {
    use std::os::unix::fs::{DirEntryExt, MetadataExt};
    let id = std::fs::symlink_metadata(dir.join(name))?.ino();
    let mut real = name.to_string();
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        if e.file_name() == name {
            return Ok(name.into());
        }
        if e.ino() == id {
            real = e.file_name().to_string_lossy().into_owned();
        }
    }
    Ok(real)
}

#[cfg(not(unix))]
fn real_name(dir: &Path, name: &str) -> std::io::Result<String> {
    Ok(file_name(&std::fs::canonicalize(dir.join(name))?))
}

/// Whether a folder between `root` and `disk` is a link: what's behind it isn't ours.
fn through_link(root: &Path, disk: &Path) -> bool {
    let folders = disk.ancestors().skip(1).take_while(|d| *d != root);
    let link = |d: &Path| std::fs::symlink_metadata(d).is_ok_and(|m| m.is_symlink());
    folders.into_iter().any(link)
}

/// Makes the folders a file goes in. A link among them could lead anywhere.
fn make_parents(root: &Path, path: &str) -> Result<(), String> {
    let mut dir = root.to_path_buf();
    let Some((folders, _)) = path.rsplit_once('/') else {
        return Ok(());
    };
    for f in folders.split('/') {
        dir.push(f);
        match std::fs::symlink_metadata(&dir) {
            Ok(m) if m.is_dir() => {
                let parent = dir.parent().unwrap_or(root).to_path_buf();
                let real = real_name(&parent, f).map_err(|_| cant_write(path))?;
                if ignored(&real) {
                    return Err(in_the_way(f));
                }
                // Left as it was, the file would show up under the old name: new
                // here, and gone from where they have it.
                if real != f {
                    std::fs::rename(parent.join(&real), &dir).map_err(|_| cant_write(path))?;
                }
            }
            Ok(_) => return Err(in_the_way(f)),
            Err(_) => std::fs::create_dir(&dir).map_err(|_| cant_write(path))?,
        }
    }
    Ok(())
}

fn in_the_way(name: &str) -> String {
    format!("“{name}” is in the way of a folder with that name.")
}

fn cant_write(path: &str) -> String {
    format!("“{path}” couldn't be updated. Is it open in another app?")
}

/// `map.rbxl` as `map (Marco's copy).rbxl`.
fn copy_name(name: &str, who: &str, n: u32) -> String {
    let who = match portable(who) {
        w if who.trim().is_empty() || !valid_name(&w) => "copy".to_string(),
        w => format!("{w}'s copy"),
    };
    let tag = match n {
        1 => format!(" ({who})"),
        _ => format!(" ({who} {n})"),
    };
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let mut stem: Vec<char> = stem.chars().collect();
    loop {
        let full = format!("{}{tag}{ext}", stem.iter().collect::<String>());
        if valid_name(&full) || stem.pop().is_none() {
            return full;
        }
    }
}

// ---- One look ----

/// Everything one look at one folder needs.
struct Folder<'a> {
    r: &'a Running,
    data_dir: &'a Path,
    row: &'a LiveRow,
    root: PathBuf,
    /// What I'm called in names of copies.
    me: &'a str,
    bin: &'a Bin,
    files: BTreeMap<String, LiveState>,
    theirs: BTreeMap<String, LiveFile>,
    /// Being written, so not to be touched yet.
    busy: HashSet<String>,
    later: HashMap<String, Instant>,
    /// Vault items of theirs that don't come by themselves.
    left: Option<HashSet<VaultId>>,
    /// How many more items the contact's vault takes.
    room: usize,
    status: Status,
    changed: bool,
}

impl Folder<'_> {
    fn put(&mut self, path: &str, state: Option<LiveState>) -> Result<(), String> {
        let store = &self.r.store;
        store
            .live_put(&self.row.id, path, state.as_ref())
            .map_err(err)?;
        match state {
            Some(s) => self.files.insert(path.into(), s),
            None => self.files.remove(path),
        };
        self.changed = true;
        Ok(())
    }

    fn next(&self) -> Result<u64, String> {
        self.r.store.live_next(&self.row.id).map_err(err)
    }

    fn problem(&mut self, e: String) {
        self.status.problem.get_or_insert(e);
    }

    /// Mine with one more edit of mine, counted if they'll hear of it.
    fn edited(&self, path: &str, hash: Option<[u8; 32]>) -> Result<LiveState, String> {
        let mut version = self.files.get(path).cloned().unwrap_or_default().version;
        version.hash = hash;
        if self.row.sends() {
            version.edits[usize::from(!self.row.mine)] = self.next()?;
        }
        Ok(LiveState {
            version,
            unsent: !self.row.mine,
            ..Default::default()
        })
    }

    fn their_row(&self, item: Option<VaultId>) -> Option<VaultRow> {
        let row = self.r.store.vault_row(&item?).ok()??;
        (!row.mine && row.contact == self.row.contact).then_some(row)
    }

    /// Nobody offers the bytes of this version, so I should.
    fn unoffered(&self, path: &str, s: &LiveState) -> bool {
        if !self.row.sends() || s.version.hash.is_none() || s.item.is_some() {
            return false;
        }
        let Some(t) = self.theirs.get(path) else {
            return true;
        };
        let v = t.version();
        if v.hash == s.version.hash {
            self.their_row(t.item).is_none_or(|r| r.gone)
        } else {
            !v.covers(&s.version)
        }
    }

    /// Takes note of what changed on this disk.
    fn notice(&mut self, scan: &Scan, look: &mut Look) -> Result<(), String> {
        let before = std::mem::replace(&mut look.seen, scan.files.clone());
        for (path, f) in &scan.files {
            let s = self.files.get(path);
            let same = s.is_some_and(|s| f.is(s));
            if same && !s.is_some_and(|s| self.unoffered(path, s)) {
                continue;
            }
            // Still being written, unless it looks the same twice.
            if before.get(path) != Some(f) || !self.take_in(path, f)? {
                self.busy.insert(path.clone());
            }
        }
        // Left out isn't gone: it may only have grown too big, or be in a folder
        // that's now a link.
        let left: HashSet<&str> = scan
            .left_out
            .iter()
            .chain(&scan.away)
            .map(|p| &p[..])
            .collect();
        let is_left = |p: &str| {
            let ends = p.match_indices('/').map(|(i, _)| &p[..i]);
            ends.chain([p]).any(|p| left.contains(p))
        };
        let there = |s: &LiveState| s.version.hash.is_some();
        let files = self
            .files
            .iter()
            .filter(|(p, s)| there(s) && !scan.files.contains_key(*p) && !is_left(p));
        let missing: HashSet<String> = files.map(|(p, _)| p.clone()).collect();
        // Some apps save by deleting first, so once isn't enough.
        let before = std::mem::replace(&mut look.missing, missing.clone());
        for path in missing {
            if before.contains(&path) {
                let gone = self.edited(&path, None)?;
                self.put(&path, Some(gone))?;
            } else {
                self.busy.insert(path);
            }
        }
        // Until the ones that just changed have been taken in, there's no
        // telling whether anything here is mine alone.
        let sorted = self.busy.is_empty();
        self.busy.extend(scan.left_out.iter().cloned());
        self.busy.extend(scan.away.iter().cloned());
        if self.row.held && !self.row.ended {
            if sorted && !self.files.values().any(|s| s.unsent) {
                self.r.store.live_release(&self.row.id).map_err(err)?;
                self.changed = true;
            } else {
                self.status.held = true;
            }
        }
        Ok(())
    }

    /// A file that's new or changed here. False if it can't be read right now.
    fn take_in(&mut self, path: &str, f: &Found) -> Result<bool, String> {
        let disk = on_disk(&self.root, path);
        let old = self.files.get(path).cloned().unwrap_or_default();
        let mut state = LiveState {
            size: f.size,
            mtime: f.mtime,
            ..old.clone()
        };
        if !self.row.sends() {
            let Ok(hash) = hash_file(&disk) else {
                return Ok(false);
            };
            if old.version.hash != Some(hash) {
                state.version.hash = Some(hash);
                state.unsent = true;
            }
            let still = Found::at(&disk) == Some(*f);
            if still {
                self.put(path, Some(state))?;
            }
            return Ok(still);
        }
        if free_space(self.data_dir).is_some_and(|d| d < f.size.saturating_add(SPARE)) {
            self.problem("There isn't enough space on your disk to share what changed.".into());
            return Ok(false);
        }
        if self.room == 0 && !self.make_room()? {
            self.problem(PutError::Full.to_string());
            return Ok(false);
        }
        let r = self.r;
        let id: VaultId = rand::random();
        let kept = std::fs::File::open(&disk)
            .map_err(MediaError::from)
            .and_then(|mut file| r.vault_staged.import(&id, &mut file));
        let (size, hash) = match kept {
            Ok(k) if Found::at(&disk) == Some(*f) => k,
            _ => {
                r.vault_staged.remove(&id);
                return Ok(false);
            }
        };
        let same = old.version.hash == Some(hash);
        let theirs = self.theirs.get(path).is_some_and(|t| t.hash == Some(hash));
        if !same {
            let new = self.edited(path, Some(hash))?;
            (state.version, state.unsent) = (new.version, new.unsent);
        }
        let bare = LiveState {
            item: None,
            ..state.clone()
        };
        // Only touched, or it's what they have: nothing to send.
        if (same && !self.unoffered(path, &old)) || (theirs && !self.unoffered(path, &bare)) {
            r.vault_staged.remove(&id);
            state.item = old.item.filter(|_| same);
            self.put(path, Some(state))?;
            return Ok(true);
        }
        let (folder, name) = self.row.slot(path);
        let item = VaultItem {
            id,
            folder,
            name,
            size,
            hash,
            ts: now_ms(),
            note: String::new(),
            live: Some(self.row.id),
        };
        let items = [item];
        let contact = &self.row.contact;
        let put = vault::put(
            &r.store,
            &r.vault,
            &r.vault_staged,
            contact,
            &items,
            now_ms(),
        );
        if let Err(e) = put {
            r.vault_staged.remove(&id);
            self.problem(err(e));
            return Ok(false);
        }
        self.room = self.room.saturating_sub(1);
        state.item = Some(id);
        self.put(path, Some(state))?;
        Ok(true)
    }

    /// Lets go of older versions, in every folder we share.
    fn make_room(&mut self) -> Result<bool, String> {
        let (store, contact) = (&self.r.store, &self.row.contact);
        for l in store.live_rows().map_err(err)? {
            if l.contact == *contact {
                store.live_prune(&l, 1).map_err(err)?;
            }
        }
        let used = store.vault_mine(contact).map_err(err)?.len();
        self.room = MAX_VAULT_ITEMS.saturating_sub(used);
        Ok(self.room > 0)
    }

    /// Brings in what they changed.
    fn follow(&mut self) -> Result<(), String> {
        let names = self.files.keys().chain(self.theirs.keys());
        let mut paths: Vec<String> = names.cloned().collect();
        paths.sort();
        paths.dedup();
        // Deleted ones first: a file can take the place of a folder, or only
        // change its capitals.
        let gone = |p: &String| self.theirs.get(p).is_none_or(|t| t.hash.is_none());
        let (first, then): (Vec<_>, Vec<_>) = paths.into_iter().partition(gone);
        for path in first.iter().chain(&then) {
            let mine = self.files.get(path).cloned().unwrap_or_default();
            let theirs = self.theirs.get(path).map(LiveFile::version);
            let role = self.row.role();
            let Some(step) = step(role, &mine.version, mine.unsent, theirs.as_ref()) else {
                continue;
            };
            if self.busy.contains(path) {
                let bytes = step.act != Act::Note && step.version.hash.is_some();
                self.status.waiting += usize::from(bytes);
                continue;
            }
            let done = match step.act {
                Act::Note => self.number(&step).and_then(|version| {
                    let unsent = step.unsent;
                    self.put(
                        path,
                        Some(LiveState {
                            version,
                            unsent,
                            ..mine
                        }),
                    )
                }),
                Act::Take if step.version.hash.is_none() => {
                    self.throw_away(path, &mine, step.version)
                }
                Act::Take | Act::KeepBoth => self.write(path, &mine, &step),
            };
            if let Err(e) = done {
                self.problem(e);
            }
        }
        Ok(())
    }

    /// What `step` leaves, with its number if it needs one. Asked for as late as
    /// possible: every number is a write to the database.
    fn number(&self, step: &Step) -> Result<Version, String> {
        let mut version = step.version;
        if step.settles {
            version.edits[1] = self.next()?;
        }
        Ok(version)
    }

    /// Whether an item of theirs only comes if it's asked for.
    fn is_stuck(&mut self, id: &VaultId) -> bool {
        let (r, contact, dir) = (self.r, &self.row.contact, self.data_dir);
        let left = self.left.get_or_insert_with(|| {
            r.store
                .vault_left(contact, free_space(dir))
                .unwrap_or_default()
        });
        left.contains(id)
    }

    /// The file on the disk is still the one I know about.
    fn untouched(&self, disk: &Path, mine: &LiveState) -> bool {
        match mine.version.hash {
            Some(_) => Found::at(disk).is_some_and(|f| f.is(mine)),
            None => std::fs::symlink_metadata(disk).is_err(),
        }
    }

    fn throw_away(&mut self, path: &str, mine: &LiveState, version: Version) -> Result<(), String> {
        let disk = on_disk(&self.root, path);
        if mine.version.hash.is_some() {
            if through_link(&self.root, &disk) || !self.untouched(&disk, mine) {
                return Ok(());
            }
            (self.bin)(&disk).map_err(|_| {
                format!("“{path}” couldn't be moved to the bin, so it's still here.")
            })?;
            // Folders this leaves empty. One that isn't stays.
            let mut dir = disk.parent();
            while let Some(d) = dir.filter(|d| *d != self.root) {
                if std::fs::remove_dir(d).is_err() {
                    break;
                }
                dir = d.parent();
            }
        }
        let state = LiveState {
            version,
            ..Default::default()
        };
        self.put(path, Some(state))
    }

    /// Puts their version in its place, once it's all here.
    fn write(&mut self, path: &str, mine: &LiveState, step: &Step) -> Result<(), String> {
        self.later.retain(|_, t| t.elapsed() < AGAIN);
        if self.later.contains_key(path) {
            self.status.waiting += 1;
            return Err(cant_write(path));
        }
        let item = self.theirs.get(path).and_then(|t| t.item);
        let ready = self.their_row(item).filter(|r| {
            let same = Some(r.item.hash) == step.version.hash;
            same && r.state == VaultState::Done && self.r.vault.len(&r.item.id) == Some(r.item.size)
        });
        let Some(from) = ready.map(|r| r.item) else {
            match item.filter(|i| self.is_stuck(i)) {
                Some(i) => self.status.stuck.push(hex::encode(i)),
                None => self.status.waiting += 1,
            }
            return Ok(());
        };
        // On most Macs and Windows PCs these would be one file.
        let low = path.to_lowercase();
        let twin = |(p, s): (&String, &LiveState)| {
            s.version.hash.is_some() && p != path && p.to_lowercase() == low
        };
        if self.files.iter().any(twin) || !valid_path(&self.row.name, path) {
            self.status.left_out.push(path.into());
            return Ok(());
        }
        if free_space(&self.root).is_some_and(|d| d < from.size.saturating_add(SPARE)) {
            self.status.waiting += 1;
            return Err("There isn't enough space on your disk to bring in what changed.".into());
        }
        let disk = on_disk(&self.root, path);
        if !self.untouched(&disk, mine) {
            self.status.waiting += 1;
            return Ok(());
        }
        let version = self.number(step)?;
        let keep = step.act == Act::KeepBoth;
        let part = self
            .root
            .join(format!("{PART}{}.part", hex::encode(from.id)));
        let written = self
            .write_part(&part, &from)
            .and_then(|()| self.place(&part, &disk, path, mine, keep));
        let _ = std::fs::remove_file(&part);
        let f = match written {
            Ok(Some(f)) => f,
            other => {
                self.status.waiting += 1;
                if other.is_err() {
                    self.later.insert(path.into(), Instant::now());
                }
                return other.map(|_| ());
            }
        };
        let state = LiveState {
            version,
            unsent: step.unsent,
            item: None,
            size: f.size,
            mtime: f.mtime,
        };
        self.put(path, Some(state))
    }

    fn write_part(&self, part: &Path, from: &VaultItem) -> Result<(), String> {
        let write = || -> Result<(), Box<dyn std::error::Error>> {
            let mut out = std::fs::File::create(part)?;
            let mut at = 0;
            while at < from.size {
                let next = (at + 16 * CHUNK as u64).min(from.size);
                out.write_all(&self.r.vault.read(&from.id, at, next)?)?;
                at = next;
            }
            Ok(out.sync_all()?)
        };
        write().map_err(|_| "What changed couldn't be written to the folder.".into())
    }

    /// None if someone changed the file meanwhile: the next look sorts it out.
    fn place(
        &self,
        part: &Path,
        disk: &Path,
        path: &str,
        mine: &LiveState,
        keep: bool,
    ) -> Result<Option<Found>, String> {
        make_parents(&self.root, path)?;
        if !self.untouched(disk, mine) {
            return Ok(None);
        }
        #[cfg(unix)]
        if let Ok(m) = std::fs::metadata(disk) {
            let _ = std::fs::set_permissions(part, m.permissions());
        }
        if keep {
            let name = file_name(disk);
            let copy = (1..)
                .map(|n| disk.with_file_name(copy_name(&name, self.me, n)))
                .find(|p| std::fs::symlink_metadata(p).is_err())
                .expect("numbers don't run out");
            std::fs::rename(disk, copy).map_err(|_| cant_write(path))?;
        }
        std::fs::rename(part, disk).map_err(|_| cant_write(path))?;
        Ok(Found::at(disk))
    }

    /// Forgets files that are gone on both sides, and versions nobody needs.
    fn tidy(&mut self) -> Result<(), String> {
        let gone: Vec<String> = self
            .files
            .iter()
            .filter(|(p, s)| {
                s.version.hash.is_none() && self.theirs.get(*p).is_none_or(|t| t.hash.is_none())
            })
            .map(|(p, _)| p.clone())
            .collect();
        for p in gone {
            self.put(&p, None)?;
        }
        self.changed |= self
            .r
            .store
            .live_prune(self.row, LIVE_VERSIONS)
            .map_err(err)?;
        Ok(())
    }
}

/// Looks at every live folder on this computer once.
pub fn look(core: &AppCore, bin: &Bin) -> Result<(), String> {
    let r = core.running()?;
    let mut turn = r.live.turn.lock().expect("live lock");
    let rows = r.store.live_rows().map_err(err)?;
    turn.retain(|id, _| {
        rows.iter()
            .any(|l| l.id == *id && l.root.is_some() && !l.ended)
    });
    let me = r.store.my_profile().map_err(err)?.name;
    for row in &rows {
        let Some(root) = row.root.as_ref().filter(|_| !row.ended) else {
            continue;
        };
        let last = turn.entry(row.id).or_default();
        let used = r.store.vault_mine(&row.contact).map_err(err)?.len();
        let mut f = Folder {
            later: std::mem::take(&mut last.later),
            room: MAX_VAULT_ITEMS.saturating_sub(used),
            r,
            data_dir: &core.data_dir,
            row,
            root: root.into(),
            me: &me,
            bin,
            files: r.store.live_files(&row.id).map_err(err)?,
            theirs: match row.follows() {
                true => r.store.live_theirs(&row.id).map_err(err)?,
                false => BTreeMap::new(),
            },
            busy: HashSet::new(),
            left: None,
            status: Status::default(),
            changed: false,
        };
        let done = scan(&f.root, &row.name).and_then(|s| {
            for p in &s.parts {
                let _ = std::fs::remove_file(p);
            }
            f.status.left_out = s.left_out.clone();
            f.notice(&s, last)?;
            if row.follows() {
                f.follow()?;
            }
            f.tidy()
        });
        if let Err(e) = done {
            f.problem(e);
        }
        last.later = f.later;
        let (status, changed) = (f.status, f.changed);
        let mut all = r.live.status.lock().expect("live status lock");
        let news = all.get(&row.id) != Some(&status);
        all.insert(row.id, status);
        drop(all);
        if changed {
            r.messenger.vault_changed(&row.contact);
        }
        if changed || news {
            core.publish(UiEventView::Vault);
        }
    }
    Ok(())
}

/// The system's own Trash or Recycle Bin.
pub fn system_bin(path: &Path) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut bin = trash::TrashContext::default();
    // Through the Finder, macOS would ask for a permission first.
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        bin.set_delete_method(DeleteMethod::NsFileManager);
    }
    bin.delete(path).map_err(err)
}

/// Looks at the folders for as long as the app runs.
pub fn watch(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(EVERY);
        // A problem with one folder is on its card; the rest is tried again.
        let _ = look(&app.state::<AppCore>(), &system_bin);
    });
}

// ---- What the page asks for ----

pub fn live_list_impl(core: &AppCore) -> Result<Vec<LiveView>, String> {
    let r = core.running()?;
    let seen = crate::vault::seen_at(core)?;
    let status = r.live.status.lock().expect("live status lock").clone();
    let rows = r.store.live_rows().map_err(err)?;
    let view = |l: LiveRow| LiveView {
        id: hex::encode(l.id),
        contact: hex::encode(l.contact),
        mine: l.mine,
        fresh: !l.mine && l.ts > seen,
        status: match l.root {
            Some(_) if !l.ended => status.get(&l.id).cloned().unwrap_or_default(),
            _ => Status::default(),
        },
        ended: l.ended,
        name: l.name,
        can_edit: l.can_edit,
        root: l.root,
        ts: l.ts,
    };
    Ok(rows.into_iter().map(view).collect())
}

/// Why a folder can't be shared, if so.
fn refuse(core: &AppCore, path: &Path) -> Option<&'static str> {
    let home = std::env::home_dir().and_then(|h| dunce::canonicalize(h).ok());
    let own = dunce::canonicalize(&core.data_dir).ok();
    if path.parent().is_none() || home.is_some_and(|h| h.starts_with(path)) {
        return Some("That's too much to share: pick a folder inside it.");
    }
    own.is_some_and(|o| overlaps(&o, path))
        .then_some("YaKluu keeps its own files there. Pick another folder.")
}

/// Shares a folder with one person or more, each with their own permission.
pub fn live_share_impl(
    core: &AppCore,
    path: &str,
    people: &[(String, bool)],
) -> Result<(), String> {
    let r = core.running()?;
    let root = dunce::canonicalize(path)
        .ok()
        .filter(|p| p.is_dir())
        .ok_or("That folder isn't there any more.")?;
    if let Some(e) = refuse(core, &root) {
        return Err(e.into());
    }
    let name = portable(&file_name(&root));
    if !valid_live_name(&name) {
        return Err("That folder's name can't be used: it's too long, or hidden.".into());
    }
    let have = r.store.live_rows().map_err(err)?;
    let mut rows = Vec::new();
    for (contact, can_edit) in people {
        let contact = key_from_hex(contact)?;
        if r.store.contact(&contact).map_err(err)?.is_none() {
            return Err("That person isn't in your contacts any more.".into());
        }
        let inside = |l: &LiveRow| {
            let at = l.root.as_deref().map(Path::new);
            l.contact == contact && at.is_some_and(|p| overlaps(p, &root))
        };
        if have.iter().any(inside) {
            return Err("You already share that folder with them, or one in or around it.".into());
        }
        rows.push(LiveRow {
            id: rand::random(),
            contact,
            mine: true,
            name: name.clone(),
            can_edit: *can_edit,
            root: Some(root.to_string_lossy().into_owned()),
            ts: now_ms(),
            held: false,
            ended: false,
        });
    }
    scan(&root, &name)?;
    for row in &rows {
        r.store.live_share(row).map_err(err)?;
        r.messenger.vault_changed(&row.contact);
    }
    core.publish(UiEventView::Vault);
    Ok(())
}

fn row_of(r: &Running, id: &str) -> Result<LiveRow, String> {
    let row = r.store.live_row(&id_from_hex(id)?).map_err(err)?;
    row.ok_or_else(|| "That folder isn't shared any more.".into())
}

pub fn live_edit_impl(core: &AppCore, id: &str, can_edit: bool) -> Result<(), String> {
    let r = core.running()?;
    let _turn = r.live.turn.lock().expect("live lock");
    let row = row_of(r, id)?;
    r.store.live_set_edit(&row.id, can_edit).map_err(err)?;
    r.messenger.vault_changed(&row.contact);
    core.publish(UiEventView::Vault);
    Ok(())
}

/// Keeps a folder of theirs in a new folder inside `parent`.
pub fn live_keep_impl(core: &AppCore, id: &str, parent: &str) -> Result<(), String> {
    let r = core.running()?;
    let _turn = r.live.turn.lock().expect("live lock");
    let row = row_of(r, id)?;
    if row.mine || row.root.is_some() {
        return Err("It's on this computer already.".into());
    }
    let parent = dunce::canonicalize(parent).map_err(|_| "That folder isn't there any more.")?;
    let own = dunce::canonicalize(&core.data_dir).ok();
    let root = unused(&parent, &row.name);
    let inside = |l: &LiveRow| {
        let at = l.root.as_deref().map(Path::new);
        at.is_some_and(|p| overlaps(p, &root))
    };
    // It would be sent back, or on to someone else.
    if own.is_some_and(|o| parent.starts_with(o))
        || r.store.live_rows().map_err(err)?.iter().any(inside)
    {
        return Err("Pick a place that isn't in a shared folder.".into());
    }
    std::fs::create_dir(&root).map_err(|_| "Couldn't make a folder there. Try another place.")?;
    let at = root.to_string_lossy();
    r.store.live_set_root(&row.id, Some(&at)).map_err(err)?;
    r.messenger.vault_changed(&row.contact);
    core.publish(UiEventView::Vault);
    Ok(())
}

/// What I changed while I could only look goes to them after all.
pub fn live_release_impl(core: &AppCore, id: &str) -> Result<(), String> {
    let r = core.running()?;
    let _turn = r.live.turn.lock().expect("live lock");
    let row = row_of(r, id)?;
    if row.held {
        r.store.live_release(&row.id).map_err(err)?;
        r.messenger.vault_changed(&row.contact);
        core.publish(UiEventView::Vault);
    }
    Ok(())
}

/// Mine: no longer shared. Theirs: no longer kept here, or if they stopped
/// sharing it, forgotten. What's on the disk stays.
pub fn live_stop_impl(core: &AppCore, id: &str) -> Result<(), String> {
    let r = core.running()?;
    let _turn = r.live.turn.lock().expect("live lock");
    let row = row_of(r, id)?;
    match row.mine || row.ended {
        true => r.store.live_remove(&row.id),
        false => r.store.live_set_root(&row.id, None),
    }
    .map_err(err)?;
    r.live
        .status
        .lock()
        .expect("live status lock")
        .remove(&row.id);
    r.messenger.vault_changed(&row.contact);
    core.publish(UiEventView::Vault);
    Ok(())
}

#[tauri::command]
pub fn live_list(core: State<'_, AppCore>) -> Result<Vec<LiveView>, String> {
    live_list_impl(&core)
}

#[tauri::command]
pub async fn live_share(
    app: AppHandle,
    path: String,
    people: Vec<(String, bool)>,
) -> Result<(), String> {
    blocking(app, move |core| live_share_impl(core, &path, &people)).await
}

#[tauri::command]
pub async fn live_edit(app: AppHandle, id: String, can_edit: bool) -> Result<(), String> {
    blocking(app, move |core| live_edit_impl(core, &id, can_edit)).await
}

#[tauri::command]
pub async fn live_keep(app: AppHandle, id: String, parent: String) -> Result<(), String> {
    blocking(app, move |core| live_keep_impl(core, &id, &parent)).await
}

#[tauri::command]
pub async fn live_stop(app: AppHandle, id: String) -> Result<(), String> {
    blocking(app, move |core| live_stop_impl(core, &id)).await
}

#[tauri::command]
pub async fn live_release(app: AppHandle, id: String) -> Result<(), String> {
    blocking(app, move |core| live_release_impl(core, &id)).await
}

/// Shows the folder in the Finder or Explorer.
#[tauri::command]
pub async fn live_open(app: AppHandle, id: String) -> Result<(), String> {
    blocking(app, move |core| {
        let root = row_of(core.running()?, &id)?.root;
        let root = root.filter(|r| Path::new(r).is_dir());
        let root = root.ok_or("The folder isn't there. Was it moved, or is its disk unplugged?")?;
        tauri_plugin_opener::reveal_item_in_dir(root).map_err(err)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_is_known_by_its_real_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Maps")).unwrap();
        assert_eq!(real_name(dir.path(), "Maps").unwrap(), "Maps");
        std::fs::write(dir.path().join("Maps/kept.txt"), "x").unwrap();
        make_parents(dir.path(), "Maps/deep/one.txt").unwrap();
        assert!(dir.path().join("Maps/deep").is_dir());
        // Macs and Windows PCs have disks that ignore capitals.
        let ignores = dir.path().join("maps").exists();
        assert_eq!(ignores, cfg!(any(windows, target_os = "macos")));
        if ignores {
            assert_eq!(real_name(dir.path(), "maps").unwrap(), "Maps");
            make_parents(dir.path(), "maps/one.txt").unwrap();
            assert_eq!(real_name(dir.path(), "maps").unwrap(), "maps");
            assert!(dir.path().join("maps/kept.txt").exists());
        }
    }

    /// On Windows `GIT~1` is `.git`, where a file could run by itself.
    #[cfg(windows)]
    #[test]
    fn nothing_gets_into_a_hidden_folder_by_its_short_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(".git/hooks")).unwrap();
        // Drives can have short names turned off; then there's nothing to open.
        if dir.path().join("GIT~1").exists() {
            assert_eq!(real_name(dir.path(), "GIT~1").unwrap(), ".git");
            assert!(make_parents(dir.path(), "GIT~1/hooks/pre-commit").is_err());
        } else {
            println!("no short names on this drive");
        }
        assert!(!valid_path("Lobby", "GIT~1/hooks/pre-commit"));
    }

    /// Nothing else tries the system's own bin.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_system_bin_takes_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("yakluu-test.txt");
        std::fs::write(&file, "x").unwrap();
        system_bin(&file).unwrap();
        assert!(!file.exists());
        assert!(system_bin(&file).is_err());
    }
}
