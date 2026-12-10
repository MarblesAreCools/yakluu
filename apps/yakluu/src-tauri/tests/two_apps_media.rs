//! Two whole apps on this machine: one sends a 5 MB file, the transfer is cut
//! off partway, and the other still ends up with exactly the same bytes.

use std::time::{Duration, Instant};

use yakluu_app::commands::{add_contact_impl, send_impl};
use yakluu_app::core::AppCore;
use yakluu_app::media::{att_from_hex, read, MAX_READ};
use yakluu_core::media::CHUNK;
use yakluu_core::AttState;
use yakluu_net::{MemoryStore, NetMode};

async fn app(dir: &std::path::Path) -> AppCore {
    let (core, _rx) = AppCore::start(
        dir,
        &MemoryStore::default(),
        &MemoryStore::default(),
        NetMode::LocalOnlyForTests,
    )
    .await;
    assert_eq!(core.startup_error, None);
    core
}

async fn until(what: &str, ok: impl FnMut() -> bool) {
    within(Duration::from_secs(60), what, ok).await;
}

async fn within(limit: Duration, what: &str, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < limit, "timed out: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn five_megabytes_survive_a_cut() {
    let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (app(da.path()).await, app(db.path()).await);
    let (ra, rb) = (a.running().unwrap(), b.running().unwrap());
    let bob = add_contact_impl(&a, &rb.node.my_code().encode(), None)
        .unwrap()
        .contact
        .key;
    add_contact_impl(&b, &ra.node.my_code().encode(), None).unwrap();
    ra.messenger
        .set_addr_hint_for_tests(rb.node.public_key(), rb.node.local_addr_for_tests().await);
    rb.messenger
        .set_addr_hint_for_tests(ra.node.public_key(), ra.node.local_addr_for_tests().await);

    let data: Vec<u8> = (0..5 * 1024 * 1024u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 11) as u8)
        .collect();
    let file = da.path().join("holiday.mov.bin");
    std::fs::write(&file, &data).unwrap();
    // Slow enough to cut it off partway (80 pieces).
    ra.messenger
        .set_file_pace_for_tests(Some(Duration::from_millis(25)));
    let staged = ra.staging.stage_path(&file).unwrap();
    let m = send_impl(&a, &bob, "the video", None, vec![staged.id.clone()]).unwrap();
    let att = att_from_hex(&staged.id).unwrap();
    let msg: [u8; 16] = hex::decode(&m.id).unwrap().try_into().unwrap();
    // Downloading starts as the message arrives, not at the next 30 s check
    // (even with nobody reading the app's events, as here).
    within(Duration::from_secs(10), "downloading starts", || {
        rb.media.stored(&att) > 0
    })
    .await;

    until("a third has arrived", || {
        rb.media.stored(&att) >= 2 * 1024 * 1024
    })
    .await;
    rb.messenger.cut_files_for_tests();
    ra.messenger.set_file_pace_for_tests(None);
    until("the file is complete", || {
        rb.store.att_state(&att).ok().flatten() == Some(AttState::Done)
    })
    .await;

    // It carried on from where it stopped, in whole pieces.
    let resumed: Vec<u64> = ra
        .messenger
        .served_for_tests()
        .into_iter()
        .filter(|(id, off)| *id == att && *off > 0)
        .map(|(_, off)| off)
        .collect();
    assert!(!resumed.is_empty(), "never resumed");
    assert!(resumed.iter().all(|o| o % CHUNK as u64 == 0), "{resumed:?}");

    // Exactly the same bytes, read the way a phone reads them.
    let mut got = Vec::new();
    loop {
        let part = read(
            &rb.media,
            &rb.store,
            &msg,
            &att,
            got.len() as u64,
            MAX_READ,
            false,
        )
        .unwrap();
        if part.is_empty() {
            break;
        }
        got.extend_from_slice(&part);
    }
    assert_eq!(got.len(), data.len());
    assert!(got == data, "bytes differ");
}
