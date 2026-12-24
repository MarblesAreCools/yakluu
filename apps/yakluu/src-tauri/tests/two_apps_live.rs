//! Two whole apps on this machine and a folder that both keep on disk.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use yakluu_app::commands::add_contact_impl;
use yakluu_app::core::AppCore;
use yakluu_app::live::{
    live_edit_impl, live_keep_impl, live_list_impl, live_release_impl, live_share_impl,
    live_stop_impl, look, LiveView,
};
use yakluu_app::vault::{vault_lines_impl, vault_list_impl, vault_remove_impl};
use yakluu_core::vault::VaultState;
use yakluu_core::Profile;
use yakluu_net::{MemoryStore, NetMode};

struct One {
    dir: tempfile::TempDir,
    core: AppCore,
    /// Where the folder is here.
    root: PathBuf,
    /// The other one's key.
    to: String,
}

impl One {
    async fn start(name: &str) -> One {
        let dir = tempfile::tempdir().unwrap();
        let (db, id) = (MemoryStore::default(), MemoryStore::default());
        let at = dir.path().join("app");
        let (core, _rx) = AppCore::start(&at, &db, &id, NetMode::LocalOnlyForTests).await;
        assert_eq!(core.startup_error, None);
        let me = Profile {
            name: name.into(),
            avatar: None,
        };
        core.running().unwrap().store.set_my_profile(&me).unwrap();
        One {
            root: dir.path().join("games/Lobby"),
            dir,
            core,
            to: String::new(),
        }
    }

    /// What the app does every two seconds.
    fn look(&self) {
        let bin = self.dir.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let throw = move |p: &Path| {
            std::fs::rename(p, bin.join(p.file_name().unwrap())).map_err(|e| e.to_string())
        };
        look(&self.core, &throw).unwrap();
    }

    fn put(&self, path: &str, text: &str) {
        let p = self.root.join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn remove(&self, path: &str) {
        std::fs::remove_file(self.root.join(path)).unwrap();
    }

    fn files(&self) -> BTreeMap<String, String> {
        fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, String>) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    walk(&e.path(), root, out);
                } else if let Ok(t) = std::fs::read_to_string(e.path()) {
                    let p = e.path().strip_prefix(root).unwrap().to_path_buf();
                    out.insert(p.to_string_lossy().replace('\\', "/"), t);
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.root, &self.root, &mut out);
        out
    }

    fn folder(&self) -> LiveView {
        live_list_impl(&self.core).unwrap().remove(0)
    }

    fn binned(&self) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(self.dir.path().join("bin"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        v.sort();
        v
    }
}

/// Looks at both folders until it's so.
async fn until(a: &One, b: &One, what: &str, ok: impl Fn() -> bool) {
    let start = Instant::now();
    loop {
        a.look();
        b.look();
        if ok() {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(20),
            "timed out: {what}\nA {:?} {:?}\nB {:?} {:?}",
            a.files(),
            live_list_impl(&a.core),
            b.files(),
            live_list_impl(&b.core),
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// Long enough for anything wrong to have happened.
async fn a_while(a: &One, b: &One) {
    for _ in 0..25 {
        a.look();
        b.look();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn have(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    let own = |(p, t): &(&str, &str)| (p.to_string(), t.to_string());
    files.iter().map(own).collect()
}

/// Marco shares a folder with one file in it, and Sofía keeps it on her side too.
async fn pair(can_edit: bool, keep: bool) -> (One, One) {
    let (mut a, mut b) = (One::start("Marco").await, One::start("Sofía").await);
    let (ra, rb) = (a.core.running().unwrap(), b.core.running().unwrap());
    let to_b = add_contact_impl(&a.core, &rb.node.my_code().encode(), None).unwrap();
    let to_a = add_contact_impl(&b.core, &ra.node.my_code().encode(), None).unwrap();
    ra.messenger
        .set_addr_hint_for_tests(rb.node.public_key(), rb.node.local_addr_for_tests().await);
    rb.messenger
        .set_addr_hint_for_tests(ra.node.public_key(), ra.node.local_addr_for_tests().await);
    a.to = to_b.contact.key;
    b.to = to_a.contact.key;
    a.put("map.txt", "one");
    let people = [(a.to.clone(), can_edit)];
    live_share_impl(&a.core, &a.root.to_string_lossy(), &people).unwrap();
    until(&a, &b, "the folder is offered", || {
        !live_list_impl(&b.core).unwrap().is_empty()
    })
    .await;
    if keep {
        let parent = b.dir.path().join("work");
        std::fs::create_dir_all(&parent).unwrap();
        live_keep_impl(&b.core, &b.folder().id, &parent.to_string_lossy()).unwrap();
        b.root = b.folder().root.unwrap().into();
        assert_eq!(b.root.file_name().unwrap(), "Lobby");
        until(&a, &b, "the first file", || {
            b.files() == have(&[("map.txt", "one")])
        })
        .await;
    }
    (a, b)
}

#[tokio::test(flavor = "multi_thread")]
async fn what_i_do_in_my_folder_happens_in_theirs() {
    let (a, b) = pair(false, true).await;
    a.put("src/deep/main.luau", "print()");
    a.put("map.txt", "two");
    a.put(".env", "SECRET=1");
    a.put(".git/config", "x");
    until(&a, &b, "new and changed files", || {
        b.files() == have(&[("map.txt", "two"), ("src/deep/main.luau", "print()")])
    })
    .await;
    a.remove("src/deep/main.luau");
    until(&a, &b, "a deleted file", || {
        b.files() == have(&[("map.txt", "two")])
    })
    .await;
    assert_eq!(b.binned(), ["main.luau"]);
    assert!(!b.root.join("src").exists(), "no empty folders left");
    // One line about it in the chat, not one per save.
    let lines = vault_lines_impl(&b.core, &b.to).unwrap();
    let lines: Vec<_> = lines
        .iter()
        .map(|l| (l.count, l.folder.as_deref()))
        .collect();
    assert_eq!(lines, [(0, Some("Lobby"))]);
    assert_eq!(b.folder().status, Default::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn someone_who_can_only_view_keeps_their_edits_to_themselves() {
    let (a, b) = pair(false, true).await;
    b.put("map.txt", "sofía's");
    b.put("notes.txt", "mine");
    a_while(&a, &b).await;
    assert_eq!(a.files(), have(&[("map.txt", "one")]));
    // Nor does it wait anywhere to be sent, or reach his vault.
    let from_her = |one: &One, mine| {
        let l = vault_list_impl(&one.core).unwrap();
        l.iter().filter(|i| i.mine == mine).count()
    };
    assert_eq!((from_her(&b, true), from_her(&a, false)), (0, 0));
    // A new version comes, and hers isn't lost to it.
    a.put("map.txt", "two");
    let want = [
        ("map (Sofía's copy).txt", "sofía's"),
        ("map.txt", "two"),
        ("notes.txt", "mine"),
    ];
    until(&a, &b, "both versions", || b.files() == have(&want)).await;
    assert_eq!(a.files(), have(&[("map.txt", "two")]));
    // Every save after that is just the newest version: no copy for each.
    for text in ["three", "four", "five"] {
        a.put("map.txt", text);
        let now = [want[0], ("map.txt", text), want[2]];
        until(&a, &b, text, || b.files() == have(&now)).await;
    }
    // What he deletes goes here too, except what's hers.
    a.remove("map.txt");
    until(&a, &b, "his delete", || {
        b.files() == have(&[want[0], want[2]])
    })
    .await;
}

/// He lets her edit: what she did in her copy before that was for herself.
#[tokio::test(flavor = "multi_thread")]
async fn being_allowed_to_edit_sends_nothing_from_before() {
    let (a, b) = pair(false, true).await;
    b.put("diary.txt", "private");
    b.remove("map.txt");
    a_while(&a, &b).await;
    live_edit_impl(&a.core, &a.folder().id, true).unwrap();
    until(&a, &b, "she's asked", || b.folder().status.held).await;
    a_while(&a, &b).await;
    assert_eq!(a.files(), have(&[("map.txt", "one")]));
    assert!(a.binned().is_empty());
    // She agrees: her file goes, and his is back rather than deleted.
    live_release_impl(&b.core, &b.folder().id).unwrap();
    let both = have(&[("diary.txt", "private"), ("map.txt", "one")]);
    until(&a, &b, "both files on both", || {
        a.files() == both && b.files() == both
    })
    .await;
    assert!(!b.folder().status.held);
    assert!(a.binned().is_empty());
    b.put("diary.txt", "more");
    until(&a, &b, "an edit like any other", || {
        a.files()["diary.txt"] == "more"
    })
    .await;
    // Back to only looking: hers stay hers, and what he has of hers follows him.
    live_edit_impl(&a.core, &a.folder().id, false).unwrap();
    until(&a, &b, "she knows", || !b.folder().can_edit).await;
    b.put("map.txt", "changed");
    a_while(&a, &b).await;
    assert_eq!(a.files()["map.txt"], "one");
    a.remove("diary.txt");
    until(&a, &b, "his delete of her file", || {
        !b.root.join("diary.txt").exists()
    })
    .await;
    assert_eq!(b.files(), have(&[("map.txt", "changed")]));
}

/// With nothing of her own in it, there's nothing to ask.
#[tokio::test(flavor = "multi_thread")]
async fn being_allowed_to_edit_just_works() {
    let (a, b) = pair(false, true).await;
    live_edit_impl(&a.core, &a.folder().id, true).unwrap();
    until(&a, &b, "she knows", || b.folder().can_edit).await;
    a_while(&a, &b).await;
    assert!(!b.folder().status.held);
    b.put("new.txt", "hers");
    until(&a, &b, "her file", || a.root.join("new.txt").exists()).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn edits_go_both_ways_and_nothing_is_lost() {
    let (a, b) = pair(true, true).await;
    b.put("map.txt", "two");
    b.put("new.txt", "hers");
    until(&a, &b, "her edits", || {
        a.files() == have(&[("map.txt", "two"), ("new.txt", "hers")])
    })
    .await;
    // Both change one file, each deletes one the other changes.
    a.put("map.txt", "marco");
    b.put("map.txt", "sofía");
    a.put("new.txt", "kept");
    b.remove("new.txt");
    let want = have(&[
        ("map (Sofía's copy).txt", "sofía"),
        ("map.txt", "marco"),
        ("new.txt", "kept"),
    ]);
    // Neither hears of the other's before having done their own.
    a.look();
    b.look();
    until(&a, &b, "everything on both sides", || {
        a.files() == want && b.files() == want
    })
    .await;
    b.remove("map.txt");
    until(&a, &b, "her delete", || !a.root.join("map.txt").exists()).await;
    assert_eq!(a.binned(), ["map.txt"]);
    a_while(&a, &b).await;
    assert_eq!(a.files(), b.files());
}

/// A folder that isn't there is never one where everything was deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_folder_deletes_nothing() {
    let (a, b) = pair(true, true).await;
    for (one, other) in [(&a, &b), (&b, &a)] {
        let away = one.dir.path().join("away");
        std::fs::rename(&one.root, &away).unwrap();
        a_while(&a, &b).await;
        let problem = one.folder().status.problem.unwrap();
        assert!(problem.contains("isn't there"), "{problem}");
        assert_eq!(other.files(), have(&[("map.txt", "one")]));
        std::fs::rename(&away, &one.root).unwrap();
        a_while(&a, &b).await;
        assert_eq!(one.folder().status.problem, None);
        assert_eq!(one.files(), have(&[("map.txt", "one")]));
    }
    assert!(a.binned().is_empty() && b.binned().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_kept_only_in_the_vault_has_the_newest_files() {
    let (a, b) = pair(true, false).await;
    let here = |b: &One| -> Vec<(String, u64, bool)> {
        let l = vault_list_impl(&b.core).unwrap();
        assert!(l.iter().all(|i| i.folder == "Lobby" && !i.fresh));
        let l = l.into_iter().filter(|i| i.state == VaultState::Done);
        l.map(|i| (i.name, i.size, i.gone)).collect()
    };
    until(&a, &b, "the first version", || here(&b).len() == 1).await;
    a.put("map.txt", "a second one");
    until(&a, &b, "the second", || here(&b).len() == 2).await;
    assert_eq!(here(&b)[0], ("map.txt".into(), 12, false));
    // The sender can't take one out behind the folder's back.
    let mine = vault_list_impl(&a.core).unwrap()[0].id.clone();
    assert!(vault_remove_impl(&a.core, &[mine]).is_err());
    // What he deletes stays in her vault: it's her only copy.
    a.remove("map.txt");
    until(&a, &b, "marked as removed", || here(&b).iter().all(|i| i.2)).await;
    assert_eq!(here(&b)[0], ("map.txt".into(), 12, true));
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_leaves_the_files_where_they_are() {
    let (a, b) = pair(true, true).await;
    live_stop_impl(&b.core, &b.folder().id).unwrap();
    assert_eq!(b.folder().root, None);
    a.put("map.txt", "two");
    a_while(&a, &b).await;
    assert_eq!(b.files(), have(&[("map.txt", "one")]));
    assert_eq!(a.files(), have(&[("map.txt", "two")]));
    live_stop_impl(&a.core, &a.folder().id).unwrap();
    until(&a, &b, "no longer offered", || {
        live_list_impl(&b.core).unwrap().is_empty()
    })
    .await;
    assert_eq!(a.files(), have(&[("map.txt", "two")]));
    assert!(vault_list_impl(&a.core).unwrap().is_empty());
}

/// A folder she keeps doesn't quietly stop changing.
#[tokio::test(flavor = "multi_thread")]
async fn she_is_told_when_he_stops_sharing() {
    let (a, b) = pair(true, true).await;
    live_stop_impl(&a.core, &a.folder().id).unwrap();
    until(&a, &b, "she's told", || b.folder().ended).await;
    b.put("map.txt", "two");
    a_while(&a, &b).await;
    assert_eq!(a.files(), have(&[("map.txt", "one")]));
    assert_eq!(b.files(), have(&[("map.txt", "two")]));
    assert_eq!(vault_lines_impl(&b.core, &b.to).unwrap().len(), 1);
    live_stop_impl(&b.core, &b.folder().id).unwrap();
    assert!(live_list_impl(&b.core).unwrap().is_empty());
    assert_eq!(b.files(), have(&[("map.txt", "two")]));
}

/// She took a file out of her vault, and then wants the whole folder.
#[tokio::test(flavor = "multi_thread")]
async fn keeping_a_folder_gets_all_of_it() {
    let (a, b) = pair(false, false).await;
    let done = || {
        let l = vault_list_impl(&b.core).unwrap();
        l.iter().any(|i| i.state == VaultState::Done)
    };
    until(&a, &b, "it's here", done).await;
    let id = vault_list_impl(&b.core).unwrap()[0].id.clone();
    vault_remove_impl(&b.core, &[id]).unwrap();
    live_keep_impl(&b.core, &b.folder().id, &b.dir.path().to_string_lossy()).unwrap();
    let at = b.dir.path().join("Lobby/map.txt");
    until(&a, &b, "the file", || at.exists()).await;
    a_while(&a, &b).await;
    assert_eq!(b.folder().status, Default::default());
}

/// One that won't come by itself isn't "on its way", and waiting costs nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_wont_come_can_be_asked_for() {
    let (a, b) = pair(true, false).await;
    // Not before it's here: one that's on its way would arrive after all.
    let done = || {
        let l = vault_list_impl(&b.core).unwrap();
        l.iter().any(|i| i.state == VaultState::Done)
    };
    until(&a, &b, "it's here", done).await;
    let r = b.core.running().unwrap();
    let id = r.store.vault_rows(None).unwrap()[0].item.id;
    r.store.vault_set_state(&id, VaultState::Failed).unwrap();
    live_keep_impl(&b.core, &b.folder().id, &b.dir.path().to_string_lossy()).unwrap();
    // She has one of that name herself, so this will be hers to settle.
    std::fs::write(b.dir.path().join("Lobby/map.txt"), "hers").unwrap();
    b.look();
    b.look();
    let live = r.store.live_rows().unwrap()[0].id;
    let before = r.store.live_next(&live).unwrap();
    a_while(&a, &b).await;
    let status = b.folder().status;
    assert_eq!((status.waiting, status.stuck.len()), (0, 1));
    assert_eq!(status.stuck, [hex::encode(id)]);
    assert_eq!(r.store.live_next(&live).unwrap(), before + 1);
    r.messenger.vault_download(&id);
    let copy = b.dir.path().join("Lobby/map (Sofía's copy).txt");
    until(&a, &b, "both", || {
        copy.exists() && b.folder().status.stuck.is_empty()
    })
    .await;
}

/// She made a file, he has it, and she stops keeping the folder: he's the one
/// who offers it from then on.
#[tokio::test(flavor = "multi_thread")]
async fn files_outlive_the_one_who_made_them() {
    let (a, b) = pair(true, true).await;
    b.put("hers.txt", "from sofía");
    until(&a, &b, "her file", || a.root.join("hers.txt").exists()).await;
    live_stop_impl(&b.core, &b.folder().id).unwrap();
    let again = b.dir.path().join("again");
    std::fs::create_dir(&again).unwrap();
    live_keep_impl(&b.core, &b.folder().id, &again.to_string_lossy()).unwrap();
    until(&a, &b, "both files, from him", || {
        ["map.txt", "hers.txt"]
            .iter()
            .all(|f| again.join("Lobby").join(f).exists())
    })
    .await;
    assert_eq!(a.files().len(), 2);
}

/// Saved often while they're away: one version goes, not all of them.
#[tokio::test(flavor = "multi_thread")]
async fn only_settled_and_newest_versions_are_kept_to_send() {
    let (a, b) = pair(true, true).await;
    until(&a, &b, "he knows she has it", || {
        vault_list_impl(&a.core).unwrap()[0].delivered
    })
    .await;
    b.core.shutdown().await;
    for n in 0..6 {
        a.put("map.txt", &"x".repeat(n + 10));
        a.look();
        a.look();
    }
    let mine = |a: &One| -> Vec<u64> {
        let l = vault_list_impl(&a.core).unwrap();
        l.iter().filter(|i| i.mine).map(|i| i.size).collect()
    };
    // The newest, and the one she has.
    assert_eq!(mine(&a), [15, 3]);
    // One that's still growing isn't taken yet.
    for n in 0..4 {
        a.put("video.mp4", &"x".repeat(n + 100));
        a.look();
    }
    assert_eq!(mine(&a), [15, 3]);
    a.look();
    assert_eq!(mine(&a), [103, 15, 3]);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_written_through_a_link() {
    let (a, b) = pair(true, true).await;
    let elsewhere = b.dir.path().join("elsewhere");
    std::fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, b.root.join("src")).unwrap();
    a.put("src/main.luau", "print()");
    until(&a, &b, "she's told", || b.folder().status.problem.is_some()).await;
    a_while(&a, &b).await;
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0);
    assert_eq!(b.folder().status.waiting, 1);
    assert_eq!(a.files().len(), 2, "and it isn't deleted on his side");
    // Nor out of one: links aren't shared.
    std::fs::write(elsewhere.join("private.txt"), "x").unwrap();
    std::os::unix::fs::symlink(elsewhere.join("private.txt"), b.root.join("l.txt")).unwrap();
    a_while(&a, &b).await;
    assert_eq!(a.files().len(), 2);
}

/// Files that are only somewhere else aren't deleted.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn moved_away_isnt_deleted() {
    let (a, b) = pair(true, true).await;
    a.put("src/main.luau", "print()");
    until(&a, &b, "both files", || b.files().len() == 2).await;
    // Behind a link now.
    let away = a.dir.path().join("away");
    std::fs::rename(a.root.join("src"), &away).unwrap();
    std::os::unix::fs::symlink(&away, a.root.join("src")).unwrap();
    // And what a Mac short of space leaves of a file that's in iCloud.
    a.remove("map.txt");
    a.put(".map.txt.icloud", "bplist00");
    a_while(&a, &b).await;
    assert_eq!(a.folder().status.left_out, ["src"]);
    assert_eq!(b.files().len(), 2);
    assert!(b.binned().is_empty());
    // Back again.
    a.remove(".map.txt.icloud");
    a.put("map.txt", "two");
    until(&a, &b, "a new version", || b.files()["map.txt"] == "two").await;
}

/// The user moved it out of the folder: it's not the folder's to bin.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_deleted_through_a_link() {
    let (a, b) = pair(true, true).await;
    a.put("src/main.luau", "print()");
    until(&a, &b, "both files", || b.files().len() == 2).await;
    let away = b.dir.path().join("away");
    std::fs::rename(b.root.join("src"), &away).unwrap();
    std::os::unix::fs::symlink(&away, b.root.join("src")).unwrap();
    a.remove("src/main.luau");
    a_while(&a, &b).await;
    a_while(&a, &b).await;
    assert!(b.binned().is_empty(), "{:?}", b.binned());
    assert!(away.join("main.luau").exists());
}

/// On disks that ignore capitals the old folder is the new one, and it stays
/// when something hidden is in it.
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_renamed_to_other_capitals_settles() {
    let (a, b) = pair(true, true).await;
    a.put("Maps/one.txt", "1");
    a.put("Maps/two.txt", "2");
    until(&a, &b, "the folder", || b.files().len() == 3).await;
    b.put("Maps/.DS_Store", "x");
    a.put("Maps/.DS_Store", "x");
    std::fs::rename(a.root.join("Maps"), a.root.join("maps")).unwrap();
    let shown = |one: &One| {
        let mut f = one.files();
        f.retain(|p, _| !p.ends_with(".DS_Store"));
        let own = |p: String| p.replace('\\', "/");
        f.into_keys().map(own).collect::<Vec<_>>()
    };
    let want = ["map.txt", "maps/one.txt", "maps/two.txt"];
    until(&a, &b, "the new name", || {
        shown(&a) == want && shown(&b) == want
    })
    .await;
    let bins = (a.binned().len(), b.binned().len());
    a_while(&a, &b).await;
    a_while(&a, &b).await;
    assert_eq!(
        (shown(&a), shown(&b)),
        (want.map(String::from).into(), want.map(String::from).into())
    );
    assert_eq!((a.binned().len(), b.binned().len()), bins);
}

#[tokio::test(flavor = "multi_thread")]
async fn some_folders_cant_be_shared() {
    let (a, _b) = pair(false, false).await;
    let share = |p: &Path| live_share_impl(&a.core, &p.to_string_lossy(), &[(a.to.clone(), true)]);
    let said = |p: &Path| share(p).unwrap_err();
    assert!(said(&a.root).contains("already share"));
    assert!(said(a.root.parent().unwrap()).contains("already share"));
    assert!(said(&a.dir.path().join("app")).contains("its own files"));
    assert!(said(a.dir.path()).contains("its own files"));
    assert!(said(Path::new("/")).contains("too much"));
    assert!(said(&a.dir.path().join("nope")).contains("isn't there"));
    let hidden = a.dir.path().join(".ssh");
    std::fs::create_dir(&hidden).unwrap();
    assert!(said(&hidden).contains("hidden"));
    let big = a.dir.path().join("big");
    std::fs::create_dir(&big).unwrap();
    for n in 0..1001 {
        std::fs::write(big.join(format!("{n}")), "").unwrap();
    }
    assert!(said(&big).contains("1000"));
    assert_eq!(live_list_impl(&a.core).unwrap().len(), 1);
}

/// Some apps save by deleting first, and a file can grow past the limit.
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_only_seems_gone_isnt_deleted() {
    let (a, b) = pair(true, true).await;
    a.remove("map.txt");
    a.look();
    a.put("map.txt", "one");
    a_while(&a, &b).await;
    assert!(b.binned().is_empty());
    // Three gigabytes of nothing: takes no room.
    let f = std::fs::File::create(a.root.join("map.txt")).unwrap();
    f.set_len(3 << 30).unwrap();
    a_while(&a, &b).await;
    assert_eq!(a.folder().status.left_out, ["map.txt"]);
    assert_eq!(b.files(), have(&[("map.txt", "one")]));
    assert!(b.binned().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn what_changed_while_the_app_was_closed_is_noticed() {
    let mut a = One::start("Marco").await;
    let (db, id) = (MemoryStore::default(), MemoryStore::default());
    let at = a.dir.path().join("again");
    let start = || AppCore::start(&at, &db, &id, NetMode::LocalOnlyForTests);
    a.core = start().await.0;
    let b = One::start("Sofía").await;
    let code = b.core.running().unwrap().node.my_code().encode();
    a.to = add_contact_impl(&a.core, &code, None).unwrap().contact.key;
    a.put("stays.txt", "1");
    a.put("goes.txt", "22");
    live_share_impl(&a.core, &a.root.to_string_lossy(), &[(a.to.clone(), true)]).unwrap();
    let items = |a: &One| -> Vec<(String, u64, String)> {
        let l = vault_list_impl(&a.core).unwrap();
        l.into_iter().map(|i| (i.name, i.size, i.id)).collect()
    };
    a.look();
    a.look();
    let before = items(&a);
    assert_eq!(before.len(), 2);
    a.core.shutdown().await;
    a.core = One::start("nobody").await.core;
    a.remove("goes.txt");
    a.put("new.txt", "333");
    a.core = start().await.0;
    a.look();
    a.look();
    let after = items(&a);
    assert_eq!((after[0].0.as_str(), after[0].1), ("new.txt", 3));
    let stays = before.iter().find(|i| i.0 == "stays.txt").unwrap();
    assert_eq!(&after[1..], std::slice::from_ref(stays), "not sent again");
}
