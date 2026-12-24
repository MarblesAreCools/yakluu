//! Two whole apps on this machine: a folder dropped in one's vault comes out of
//! the other's just as it was.

use std::path::Path;
use std::time::{Duration, Instant};

use yakluu_app::commands::add_contact_impl;
use yakluu_app::core::AppCore;
use yakluu_app::vault::{
    save_to, vault_add_impl, vault_lines_impl, vault_list_impl, vault_remove_impl,
};
use yakluu_core::vault::VaultState;
use yakluu_net::{MemoryStore, NetMode};

async fn app(dir: &Path) -> AppCore {
    let (db, id) = (MemoryStore::default(), MemoryStore::default());
    let (core, _rx) = AppCore::start(dir, &db, &id, NetMode::LocalOnlyForTests).await;
    assert_eq!(core.startup_error, None);
    core
}

async fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(
            start.elapsed() < Duration::from_secs(60),
            "timed out: {what}"
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_goes_across_whole() {
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (app(da.path()).await, app(db.path()).await);
    let (ra, rb) = (a.running().unwrap(), b.running().unwrap());
    let to_b = add_contact_impl(&a, &rb.node.my_code().encode(), None).unwrap();
    let to_a = add_contact_impl(&b, &ra.node.my_code().encode(), None).unwrap();
    ra.messenger
        .set_addr_hint_for_tests(rb.node.public_key(), rb.node.local_addr_for_tests().await);
    rb.messenger
        .set_addr_hint_for_tests(ra.node.public_key(), ra.node.local_addr_for_tests().await);

    let src = da.path().join("Lobby");
    std::fs::create_dir_all(src.join("scripts")).unwrap();
    let map: Vec<u8> = (0..3_000_001u32).map(|i| ((i * 7) >> 3) as u8).collect();
    std::fs::write(src.join("map.rbxl"), &map).unwrap();
    std::fs::write(src.join("scripts/main.luau"), "print('hi')").unwrap();
    std::fs::write(src.join("empty.txt"), "").unwrap();
    let paths = [src.to_string_lossy().into_owned()];
    vault_add_impl(&a, &to_b.contact.key, &paths, "", "first build").unwrap();

    until("everything arrived", || {
        let l = vault_list_impl(&b).unwrap();
        l.len() == 3 && l.iter().all(|i| i.state == VaultState::Done)
    })
    .await;
    until("and I know it did", || {
        vault_list_impl(&a).unwrap().iter().all(|i| i.delivered)
    })
    .await;
    let lines = vault_lines_impl(&b, &to_a.contact.key).unwrap();
    assert_eq!(lines.iter().map(|l| l.count).collect::<Vec<_>>(), [3]);

    // Taken back by the sender: the copy that arrived stays, and saves.
    let ids: Vec<_> = vault_list_impl(&a)
        .unwrap()
        .into_iter()
        .map(|i| i.id)
        .collect();
    vault_remove_impl(&a, &ids).unwrap();
    until("marked as removed", || {
        vault_list_impl(&b).unwrap().iter().all(|i| i.gone)
    })
    .await;
    assert_eq!(vault_list_impl(&b).unwrap().len(), 3);
    let out = tempfile::tempdir().unwrap();
    let top = save_to(&b, &ids, Some("Lobby"), out.path()).unwrap();
    assert!(std::fs::read(top.join("map.rbxl")).unwrap() == map);
    assert_eq!(
        std::fs::read_to_string(top.join("scripts/main.luau")).unwrap(),
        "print('hi')"
    );
    assert_eq!(std::fs::read(top.join("empty.txt")).unwrap(), b"");
}
