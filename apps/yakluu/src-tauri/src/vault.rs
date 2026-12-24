//! The vault on this computer: adding files and folders for someone, listing
//! what's there, and saving copies. The rules and the syncing are in the core.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use yakluu_core::media::{MediaError, MediaStore, CHUNK};
use yakluu_core::now_ms;
use yakluu_core::vault::{
    self, valid_folder, valid_name, valid_note, VaultId, VaultItem, VaultRow, VaultState,
    MAX_VAULT_FILE, MAX_VAULT_ITEMS, MAX_VAULT_NOTE,
};

use crate::commands::{blocking, id_from_hex, key_from_hex};
use crate::core::{AppCore, UiEventView};

/// Left behind by the system in folders; nobody means to send them.
const JUNK: &[&str] = &[".DS_Store", "Thumbs.db", "desktop.ini"];
/// Disk space left over after adding files.
const SPARE: u64 = 1024 * 1024 * 1024;
/// When the vault page was last looked at.
const SEEN: &str = "vault_seen";
/// Lines shown in a chat, newest ones.
const MAX_LINES: usize = 200;
const CANT_SAVE: &str = "Couldn't save the file there. Try another folder.";
const NOT_HERE: &str = "That file isn't on this computer (yet).";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct VaultItemView {
    pub id: String,
    pub contact: String,
    pub folder: String,
    pub name: String,
    pub size: u64,
    /// When it was added here.
    pub ts: i64,
    pub note: String,
    pub mine: bool,
    pub state: VaultState,
    pub delivered: bool,
    /// They took it off their list; my copy stays.
    pub gone: bool,
    /// Theirs, and new since the page was last looked at.
    pub fresh: bool,
}

/// "Sofía added 3 files", for the chat.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct VaultLine {
    pub id: String,
    pub contact: String,
    pub ts: i64,
    pub mine: bool,
    pub count: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct VaultAdded {
    pub added: usize,
    /// Already there, unchanged.
    pub skipped: usize,
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn seen_at(core: &AppCore) -> Result<i64, String> {
    let s = core.running()?.store.setting(SEEN).map_err(err)?;
    Ok(s.and_then(|s| s.parse().ok()).unwrap_or(0))
}

pub fn vault_list_impl(core: &AppCore) -> Result<Vec<VaultItemView>, String> {
    let seen = seen_at(core)?;
    let rows = core.running()?.store.vault_rows(None).map_err(err)?;
    Ok(rows
        .into_iter()
        .map(|r| VaultItemView {
            id: hex::encode(r.item.id),
            contact: hex::encode(r.contact),
            folder: r.item.folder,
            name: r.item.name,
            size: r.item.size,
            ts: r.seen,
            note: r.item.note,
            mine: r.mine,
            state: r.state,
            delivered: r.delivered,
            gone: r.gone,
            fresh: !r.mine && r.seen > seen,
        })
        .collect())
}

/// The page showed everything up to `ts`: none of that is new any more.
pub fn vault_seen_impl(core: &AppCore, ts: i64) -> Result<(), String> {
    let ts = ts.max(seen_at(core)?);
    let store = &core.running()?.store;
    store.set_setting(SEEN, &ts.to_string()).map_err(err)
}

/// What was added in the chat with `contact`, oldest first. Files that came in
/// one go share their time, and one line.
pub fn vault_lines_impl(core: &AppCore, contact: &str) -> Result<Vec<VaultLine>, String> {
    let key = key_from_hex(contact)?;
    let rows = core.running()?.store.vault_rows(Some(&key)).map_err(err)?;
    let mut out: Vec<VaultLine> = Vec::new();
    for r in rows {
        let full = out.len() == MAX_LINES;
        match out.last_mut() {
            Some(l) if l.ts == r.seen && l.mine == r.mine => l.count += 1,
            _ if full => break,
            _ => out.push(VaultLine {
                id: hex::encode(r.item.id),
                contact: contact.into(),
                ts: r.seen,
                mine: r.mine,
                count: 1,
            }),
        }
    }
    out.reverse();
    Ok(out)
}

// ---- Adding ----

/// A name any computer can keep. macOS allows some that Windows doesn't.
fn portable(name: &str) -> String {
    let allowed = |c: char| valid_name(&format!("a{c}a"));
    let n: String = name
        .chars()
        .map(|c| if allowed(c) { c } else { '_' })
        .collect();
    let n = n.trim_start_matches(' ').trim_end_matches([' ', '.']);
    if valid_name(n) {
        n.into()
    } else {
        format!("_{n}")
    }
}

struct Found {
    path: PathBuf,
    folder: String,
    name: String,
    size: u64,
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.into()
    } else {
        format!("{folder}/{name}")
    }
}

/// Finds the files behind `path`: itself, or everything in it. Links inside
/// folders aren't followed, so nothing from elsewhere comes along.
fn gather(path: &Path, folder: &str, top: bool, out: &mut Vec<Found>) -> Result<(), String> {
    let raw = file_name(path);
    let name = portable(&raw);
    let unreadable = |_| format!("Couldn't read “{raw}”.");
    let meta = if top {
        std::fs::metadata(path)
    } else {
        std::fs::symlink_metadata(path)
    }
    .map_err(unreadable)?;
    if meta.is_dir() {
        let inside = join(folder, &name);
        if !valid_folder(&inside) {
            return Err(format!(
                "“{raw}” has folders nested too deep, or with names that are too long."
            ));
        }
        let mut entries: Vec<_> = std::fs::read_dir(path)
            .and_then(|d| d.collect::<Result<Vec<_>, _>>())
            .map_err(unreadable)?;
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            gather(&e.path(), &inside, false, out)?;
        }
    } else if meta.is_file() && (top || !JUNK.contains(&raw.as_str())) {
        if meta.len() > MAX_VAULT_FILE {
            return Err(format!("“{raw}” is bigger than 2 GB."));
        }
        if !valid_name(&name) {
            return Err(format!("The name “{raw}” is too long."));
        }
        if out.len() == MAX_VAULT_ITEMS {
            return Err(format!(
                "That's over {MAX_VAULT_ITEMS} files. Put them in a ZIP file and add that."
            ));
        }
        out.push(Found {
            path: path.into(),
            folder: folder.into(),
            name,
            size: meta.len(),
        });
    }
    Ok(())
}

/// Free space where the vault is, if the system says.
pub fn free_space(dir: &Path) -> Option<u64> {
    fs4::available_space(dir).ok()
}

/// Adds files and folders for `contact`, all or none.
pub fn vault_add_impl(
    core: &AppCore,
    contact: &str,
    paths: &[String],
    folder: &str,
    note: &str,
) -> Result<VaultAdded, String> {
    let r = core.running()?;
    let key = key_from_hex(contact)?;
    if r.store.contact(&key).map_err(err)?.is_none() {
        return Err("That person isn't in your contacts any more.".into());
    }
    let folder: Vec<_> = folder
        .split('/')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(portable)
        .collect();
    let folder = folder.join("/");
    if !valid_folder(&folder) {
        return Err("That folder name is too long, or has too many folders in it.".into());
    }
    let note = note.trim();
    if !valid_note(note) {
        return Err(format!("Keep the note under {MAX_VAULT_NOTE} characters."));
    }
    let mut found = Vec::new();
    for p in paths {
        gather(Path::new(p), &folder, true, &mut found)?;
    }
    let total: u64 = found.iter().map(|f| f.size).sum();
    let short = "There isn't enough space on your disk. The vault keeps its own copy.";
    if free_space(&core.data_dir).is_some_and(|f| f < total.saturating_add(SPARE)) {
        return Err(short.into());
    }

    let mine = r.store.vault_mine(&key).map_err(err)?;
    let mut items: Vec<VaultItem> = Vec::new();
    let mut skipped = 0;
    let discard = |items: &[VaultItem]| items.iter().for_each(|i| r.vault_staged.remove(&i.id));
    for f in &found {
        let id: VaultId = rand::random();
        let kept = std::fs::File::open(&f.path)
            .map_err(MediaError::from)
            .and_then(|mut file| r.vault_staged.import(&id, &mut file));
        let (size, hash) = match kept {
            Ok(k) => k,
            Err(e) => {
                discard(&items);
                r.vault_staged.remove(&id);
                return Err(match e {
                    MediaError::TooLarge => format!("“{}” is bigger than 2 GB.", f.name),
                    _ => format!("Couldn't read “{}”.", f.name),
                });
            }
        };
        // The same file again (a folder dropped twice) isn't a new version.
        let newest = mine
            .iter()
            .chain(&items)
            .rfind(|i| i.folder == f.folder && i.name == f.name);
        if newest.is_some_and(|i| i.hash == hash) {
            r.vault_staged.remove(&id);
            skipped += 1;
            continue;
        }
        items.push(VaultItem {
            id,
            folder: f.folder.clone(),
            name: f.name.clone(),
            size,
            hash,
            ts: now_ms(),
            note: note.into(),
        });
    }
    if !items.is_empty() {
        let put = vault::put(&r.store, &r.vault, &r.vault_staged, &key, &items, now_ms());
        if let Err(e) = put {
            discard(&items);
            return Err(err(e));
        }
        r.messenger.vault_changed(&key);
        core.publish(UiEventView::Vault);
    }
    Ok(VaultAdded {
        added: items.len(),
        skipped,
    })
}

pub fn vault_remove_impl(core: &AppCore, ids: &[String]) -> Result<(), String> {
    let r = core.running()?;
    let mut contacts = HashSet::new();
    for id in ids {
        let id = id_from_hex(id)?;
        // One that's already gone is fine.
        if let Some(row) = r.store.vault_row(&id).map_err(err)? {
            r.store.vault_remove(&id).map_err(err)?;
            contacts.insert(row.contact);
        }
    }
    for c in &contacts {
        r.messenger.vault_changed(c);
    }
    core.publish(UiEventView::Vault);
    Ok(())
}

// ---- Saving ----

/// `name`, or `name (2)` and so on, whichever isn't there yet.
fn unused(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (1..)
        .map(|n| match n {
            1 => dir.join(name),
            n => dir.join(format!("{stem} ({n}){ext}")),
        })
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .expect("numbers don't run out")
}

/// Writes one file, without ever replacing one that's there.
fn save_one(media: &MediaStore, row: &VaultRow, dir: &Path) -> Result<PathBuf, String> {
    let i = &row.item;
    // Checked when it arrived; once more before it touches the disk.
    if !valid_name(&i.name) || !valid_folder(&i.folder) {
        return Err(CANT_SAVE.into());
    }
    if media.len(&i.id) != Some(i.size) {
        return Err(NOT_HERE.into());
    }
    let to = unused(dir, &i.name);
    let write = || -> Result<(), String> {
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&to)
            .map_err(|_| CANT_SAVE.to_string())?;
        let mut at = 0;
        while at < i.size {
            let next = (at + 16 * CHUNK as u64).min(i.size);
            let piece = media
                .read(&i.id, at, next)
                .map_err(|_| NOT_HERE.to_string())?;
            out.write_all(&piece)
                .map_err(|_| "Couldn't save it all. Is your disk full?".to_string())?;
            at = next;
        }
        out.sync_all().map_err(|_| CANT_SAVE.to_string())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&to);
        return Err(e);
    }
    Ok(to)
}

/// Saves items in `dir`. With `base`, the items are that folder: it's made anew
/// in `dir` with its folders inside. Returns what to show in the file manager.
pub fn save_to(
    core: &AppCore,
    ids: &[String],
    base: Option<&str>,
    dir: &Path,
) -> Result<PathBuf, String> {
    let r = core.running()?;
    let mut rows = Vec::new();
    for id in ids {
        let row = r.store.vault_row(&id_from_hex(id)?).map_err(err)?;
        rows.push(row.ok_or(NOT_HERE)?);
    }
    let Some(base) = base else {
        let mut first = None;
        for row in &rows {
            let p = save_one(&r.vault, row, dir)?;
            first.get_or_insert(p);
        }
        return first.ok_or_else(|| NOT_HERE.into());
    };
    let name = base.rsplit('/').next().unwrap_or_default();
    if base.is_empty() || !valid_folder(base) {
        return Err(CANT_SAVE.into());
    }
    let top = unused(dir, name);
    for row in &rows {
        let inside = match row.item.folder.strip_prefix(base) {
            Some("") => "",
            Some(rest) if rest.starts_with('/') => &rest[1..],
            _ => return Err(CANT_SAVE.into()),
        };
        let mut to = top.clone();
        to.extend(inside.split('/').filter(|p| !p.is_empty()));
        std::fs::create_dir_all(&to).map_err(|_| CANT_SAVE.to_string())?;
        save_one(&r.vault, row, &to)?;
    }
    Ok(top)
}

// ---- Commands ----

#[tauri::command]
pub fn vault_list(core: State<'_, AppCore>) -> Result<Vec<VaultItemView>, String> {
    vault_list_impl(&core)
}

#[tauri::command]
pub fn vault_lines(core: State<'_, AppCore>, contact: String) -> Result<Vec<VaultLine>, String> {
    vault_lines_impl(&core, &contact)
}

#[tauri::command]
pub fn vault_seen(core: State<'_, AppCore>, ts: i64) -> Result<(), String> {
    vault_seen_impl(&core, ts)
}

#[tauri::command]
pub async fn vault_add(
    app: AppHandle,
    contact: String,
    paths: Vec<String>,
    folder: String,
    note: String,
) -> Result<VaultAdded, String> {
    blocking(app, move |core| {
        vault_add_impl(core, &contact, &paths, &folder, &note)
    })
    .await
}

#[tauri::command]
pub async fn vault_remove(app: AppHandle, ids: Vec<String>) -> Result<(), String> {
    blocking(app, move |core| vault_remove_impl(core, &ids)).await
}

#[tauri::command]
pub fn vault_download(core: State<'_, AppCore>, id: String) -> Result<(), String> {
    let id = id_from_hex(&id)?;
    core.running()?.messenger.vault_download(&id);
    Ok(())
}

/// Saves to Downloads, or where the person picks, and shows it in the file
/// manager. False if they cancelled.
#[tauri::command]
pub async fn vault_save(
    app: AppHandle,
    ids: Vec<String>,
    base: Option<String>,
    pick: bool,
) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    blocking(app, move |core| {
        let downloads = handle.path().download_dir().ok();
        let dir = match downloads {
            Some(d) if !pick => d,
            d => {
                let mut dialog = handle.dialog().file();
                if let Some(d) = d {
                    dialog = dialog.set_directory(d);
                }
                match dialog.blocking_pick_folder() {
                    Some(p) => p.into_path().map_err(|_| CANT_SAVE.to_string())?,
                    None => return Ok(false),
                }
            }
        };
        let saved = save_to(core, &ids, base.as_deref(), &dir)?;
        // Shown, never opened: running it is up to the person.
        let _ = tauri_plugin_opener::reveal_item_in_dir(&saved);
        Ok(true)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unread::ViewerId;
    use yakluu_core::messenger::UiEvent;
    use yakluu_core::{Contact, Key};
    use yakluu_net::{MemoryStore, NetMode};

    const SOFIA: Key = [7; 32];

    async fn core(dir: &Path) -> AppCore {
        let (db, id) = (MemoryStore::default(), MemoryStore::default());
        let (core, _rx) =
            AppCore::start(&dir.join("app"), &db, &id, NetMode::LocalOnlyForTests).await;
        let store = &core.running().unwrap().store;
        store
            .add_contact(&Contact {
                key: SOFIA,
                nickname: None,
                name: None,
                avatar: None,
                added_at: 0,
            })
            .unwrap();
        core
    }

    fn file(path: PathBuf, bytes: &[u8]) -> String {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn add(core: &AppCore, paths: &[String], folder: &str) -> Result<VaultAdded, String> {
        vault_add_impl(core, &hex::encode(SOFIA), paths, folder, " for tonight ")
    }

    fn listed(core: &AppCore) -> Vec<String> {
        let mut v: Vec<_> = vault_list_impl(core)
            .unwrap()
            .iter()
            .map(|i| join(&i.folder, &i.name))
            .collect();
        v.sort();
        v
    }

    /// Nothing waits in the staging folder once an add is over.
    fn staged_files(core: &AppCore) -> usize {
        std::fs::read_dir(core.data_dir.join(crate::core::VAULT_STAGING_DIR))
            .unwrap()
            .count()
    }

    #[tokio::test]
    async fn a_dropped_folder_keeps_its_shape_there_and_back() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let src = dir.path().join("Lobby");
        file(src.join("a.txt"), b"one");
        file(src.join("scripts/main.luau"), b"two");
        file(src.join("scripts/.DS_Store"), b"junk");
        file(src.join("what?.txt"), b"three");
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/passwd", src.join("link")).unwrap();
        let paths = [src.to_string_lossy().into_owned()];
        let r = add(&core, &paths, " Map / v2 ").unwrap();
        assert_eq!(
            r,
            VaultAdded {
                added: 3,
                skipped: 0
            }
        );
        let want = [
            "Map/v2/Lobby/a.txt",
            "Map/v2/Lobby/scripts/main.luau",
            "Map/v2/Lobby/what_.txt",
        ];
        assert_eq!(listed(&core), want);
        assert_eq!(vault_list_impl(&core).unwrap()[0].note, "for tonight");
        assert_eq!(staged_files(&core), 0);

        // The same folder again: only what changed is new.
        file(src.join("a.txt"), b"one, changed");
        let r = add(&core, &paths, "Map/v2").unwrap();
        assert_eq!(
            r,
            VaultAdded {
                added: 1,
                skipped: 2
            }
        );
        assert_eq!(listed(&core).len(), 4);

        // Saved over a folder of the same name: that one isn't touched.
        let out = dir.path().join("out");
        file(out.join("Lobby/a.txt"), b"mine");
        let ids: Vec<_> = vault_list_impl(&core)
            .unwrap()
            .into_iter()
            .map(|i| i.id)
            .collect();
        let saved = save_to(&core, &ids, Some("Map/v2/Lobby"), &out).unwrap();
        assert_eq!(saved, out.join("Lobby (2)"));
        let read = |p: &str| std::fs::read_to_string(out.join(p)).unwrap();
        assert_eq!(read("Lobby/a.txt"), "mine");
        assert_eq!(read("Lobby (2)/scripts/main.luau"), "two");
        // Two versions of one file: newest first, both kept.
        assert_eq!(read("Lobby (2)/a.txt"), "one, changed");
        assert_eq!(read("Lobby (2)/a (2).txt"), "one");
        // A folder the items aren't in.
        assert!(save_to(&core, &ids, Some("Map/v2/Lob"), &out).is_err());
        assert!(save_to(&core, &ids, Some("../x"), &out).is_err());
    }

    #[tokio::test]
    async fn adding_is_all_or_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let good = file(dir.path().join("good.txt"), b"x");
        let gone = dir.path().join("gone.txt").to_string_lossy().into_owned();
        assert_eq!(
            add(&core, &[good.clone(), gone], "").unwrap_err(),
            "Couldn't read “gone.txt”."
        );
        let big = file(dir.path().join("big.zip"), b"");
        let f = std::fs::OpenOptions::new().write(true).open(&big).unwrap();
        f.set_len(MAX_VAULT_FILE + 1).unwrap();
        assert_eq!(
            add(&core, &[good.clone(), big], "").unwrap_err(),
            "“big.zip” is bigger than 2 GB."
        );
        let many = dir.path().join("many");
        for n in 0..=MAX_VAULT_ITEMS {
            file(many.join(n.to_string()), b"");
        }
        let many = many.to_string_lossy().into_owned();
        assert!(add(&core, &[many], "").unwrap_err().contains("ZIP"));
        let deep = dir.path().join("1/2/3/4/5/6/7/8/9/x");
        file(deep, b"");
        let deep = dir.path().join("1").to_string_lossy().into_owned();
        assert!(add(&core, &[deep], "")
            .unwrap_err()
            .contains("nested too deep"));
        assert!(vault_add_impl(&core, &hex::encode([9; 32]), &[good], "", "").is_err());
        assert_eq!((listed(&core).len(), staged_files(&core)), (0, 0));
    }

    #[tokio::test]
    async fn removing_mine_frees_its_space_and_tells_the_page() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let path = file(dir.path().join("a.txt"), b"x");
        add(&core, &[path], "").unwrap();
        let id = vault_list_impl(&core).unwrap()[0].id.clone();
        let mut events = core.subscribe();
        let bytes = id_from_hex(&id).unwrap();
        assert_eq!(core.running().unwrap().vault.len(&bytes), Some(1));
        vault_remove_impl(&core, std::slice::from_ref(&id)).unwrap();
        assert_eq!(core.running().unwrap().vault.len(&bytes), None);
        assert_eq!(events.try_recv().unwrap(), UiEventView::Vault);
        assert!(listed(&core).is_empty());
        vault_remove_impl(&core, std::slice::from_ref(&id)).unwrap();
        assert!(save_to(&core, &[id], None, dir.path()).is_err());
    }

    fn theirs(n: u8, name: &str) -> VaultItem {
        VaultItem {
            id: [n; 16],
            folder: String::new(),
            name: name.into(),
            size: 1,
            hash: [n; 32],
            ts: 0,
            note: String::new(),
        }
    }

    #[tokio::test]
    async fn arrivals_are_new_until_seen_and_make_one_line() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let store = &core.running().unwrap().store;
        let (one, two, three) = (theirs(1, "a"), theirs(2, "b"), theirs(3, "c"));
        store
            .vault_merge(&SOFIA, &[one.clone(), two.clone()], 1000)
            .unwrap();
        store.vault_merge(&SOFIA, &[one, two, three], 2000).unwrap();
        let path = file(dir.path().join("a.txt"), b"x");
        add(&core, &[path], "").unwrap();
        let lines = vault_lines_impl(&core, &hex::encode(SOFIA)).unwrap();
        let shape: Vec<_> = lines.iter().map(|l| (l.mine, l.count)).collect();
        assert_eq!(shape, [(false, 2), (false, 1), (true, 1)]);
        assert!(vault_lines_impl(&core, &hex::encode([9; 32]))
            .unwrap()
            .is_empty());

        let fresh = || {
            vault_list_impl(&core)
                .unwrap()
                .iter()
                .filter(|i| i.fresh)
                .count()
        };
        assert_eq!(fresh(), 3, "mine is never new");
        // One that came in while the page was drawing stays new.
        vault_seen_impl(&core, 1000).unwrap();
        assert_eq!(fresh(), 1);
        vault_seen_impl(&core, 2000).unwrap();
        vault_seen_impl(&core, 1).unwrap();
        assert_eq!(fresh(), 0);
    }

    #[tokio::test]
    async fn an_arrival_counts_as_one_unread_and_says_nothing_about_files() {
        let dir = tempfile::tempdir().unwrap();
        let core = core(dir.path()).await;
        let mut n = crate::notify::Notifier::default();
        let news = |added| UiEvent::Vault {
            contact: SOFIA,
            added,
        };
        assert_eq!(n.arrived(&news(3)), Some(SOFIA));
        assert_eq!(n.arrived(&news(0)), None);
        assert_eq!(crate::core::arrival(&news(3)), Some(SOFIA));
        assert_eq!(crate::core::arrival(&news(0)), None);
        assert!(core.on_arrived(&SOFIA));
        assert_eq!(core.unread_total(), 1);
        core.set_viewer(ViewerId::Desktop, Some(SOFIA));
        assert!(!core.on_arrived(&SOFIA));
    }

    #[test]
    fn names_are_made_to_work_everywhere() {
        for (from, to) in [
            ("map.rbxl", "map.rbxl"),
            ("a:b?.txt", "a_b_.txt"),
            ("trailing. ", "trailing"),
            ("con.txt", "_con.txt"),
            ("...", "_"),
        ] {
            assert_eq!(portable(from), to);
        }
        for odd in ["", " ", "NUL", "é", "\u{202E}x"] {
            assert!(valid_name(&portable(odd)), "{odd:?}");
        }
    }
}
