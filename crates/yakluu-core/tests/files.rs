//! Attachments travelling between two real nodes on localhost (`yakluu/files/1`).

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use yakluu_core::apply::{local_delete, local_send};
use yakluu_core::files::{self, What, FILES_ALPN};
use yakluu_core::media::{MediaStore, CHUNK};
use yakluu_core::messenger::{ConnState, Messenger, UiEvent};
use yakluu_core::room::{Held, DISK_SPARE};
use yakluu_core::vault::{self, VaultItem, VaultState, AUTO_FILE, MAX_VAULT_FILE};
use yakluu_core::{own, AttState, Attachment, Contact, Key, Store};
use yakluu_net::{NetMode, Node, CHAT_ALPN};

const WAIT: Duration = Duration::from_secs(30);

async fn node(secret: [u8; 32]) -> Node {
    Node::start_with(
        secret,
        NetMode::LocalOnlyForTests,
        vec![CHAT_ALPN.to_vec(), FILES_ALPN.to_vec()],
    )
    .await
    .unwrap()
}

fn add(store: &Store, key: Key) {
    store
        .add_contact(&Contact {
            key,
            nickname: None,
            name: None,
            avatar: None,
            added_at: 0,
        })
        .unwrap();
}

struct Peer {
    secret: [u8; 32],
    node: Node,
    store: Arc<Store>,
    media: Arc<MediaStore>,
    vault: Arc<MediaStore>,
    /// Disk space it believes is free.
    free: Arc<AtomicU64>,
    /// Runs out right after the next look.
    runs_out: Arc<AtomicBool>,
    /// How often it looked for something to download.
    looks: Arc<AtomicU64>,
    m: Messenger,
    rx: UnboundedReceiver<UiEvent>,
    _dir: tempfile::TempDir,
}

impl Peer {
    fn key(&self) -> Key {
        self.node.public_key()
    }
}

async fn start(secret: [u8; 32], contacts: &[Key]) -> Peer {
    let store = Arc::new(Store::open_in_memory(&[7; 32]).unwrap());
    store.set_identity(secret);
    for k in contacts {
        add(&store, *k);
    }
    start_with(secret, store).await
}

/// With a store from before, but none of its files.
async fn start_with(secret: [u8; 32], store: Arc<Store>) -> Peer {
    let dir = tempfile::tempdir().unwrap();
    let media = Arc::new(MediaStore::open(dir.path(), &[7; 32]).unwrap());
    let node = node(secret).await;
    let (m, rx) = Messenger::start(node.clone(), store.clone()).await;
    m.enable_files(media.clone());
    let vault = MediaStore::open(&dir.path().join("vault"), &[7; 32]).unwrap();
    let vault = Arc::new(vault.with_limit(MAX_VAULT_FILE));
    let free = Arc::new(AtomicU64::new(u64::MAX));
    let looks = Arc::new(AtomicU64::new(0));
    let runs_out = Arc::new(AtomicBool::new(false));
    let (f, l, r) = (free.clone(), looks.clone(), runs_out.clone());
    m.enable_vault(
        vault.clone(),
        Box::new(move || {
            l.fetch_add(1, Ordering::Relaxed);
            let left = f.load(Ordering::Relaxed);
            if r.swap(false, Ordering::Relaxed) {
                f.store(0, Ordering::Relaxed);
            }
            Some(left)
        }),
    );
    Peer {
        secret,
        node,
        store,
        media,
        vault,
        free,
        runs_out,
        looks,
        m,
        rx,
        _dir: dir,
    }
}

async fn keys() -> ([u8; 32], Key) {
    let s: [u8; 32] = rand::random();
    let n = node(s).await;
    let k = n.public_key();
    n.close().await;
    (s, k)
}

async fn introduce(a: &Peer, b: &Peer) {
    a.m.set_addr_hint_for_tests(b.key(), b.node.local_addr_for_tests().await);
    b.m.set_addr_hint_for_tests(a.key(), a.node.local_addr_for_tests().await);
}

async fn pair() -> (Peer, Peer) {
    let ((sa, ka), (sb, kb)) = (keys().await, keys().await);
    let a = start(sa, &[kb]).await;
    let b = start(sb, &[ka]).await;
    introduce(&a, &b).await;
    (a, b)
}

fn data(n: usize, seed: u8) -> Vec<u8> {
    (0..n)
        .map(|i| (i as u8).wrapping_mul(seed).wrapping_add(seed))
        .collect()
}

/// Stores `bytes` in `p`'s media and describes it.
fn stage(p: &Peer, id: u8, bytes: &[u8]) -> Attachment {
    let (size, hash) = p.media.import(&[id; 16], &mut Cursor::new(bytes)).unwrap();
    Attachment {
        id: [id; 16],
        name: format!("file {id}.bin"),
        mime: "application/octet-stream".into(),
        size,
        hash,
        thumb: None,
        width: None,
        height: None,
        duration_ms: None,
    }
}

/// `stage`, for a group: the id says whose it is.
fn stage_own(p: &Peer, id: u8, bytes: &[u8]) -> Attachment {
    let id = own([id; 16], &p.key());
    let (size, hash) = p.media.import(&id, &mut Cursor::new(bytes)).unwrap();
    Attachment {
        id,
        name: "file.bin".into(),
        mime: "application/octet-stream".into(),
        size,
        hash,
        thumb: None,
        width: None,
        height: None,
        duration_ms: None,
    }
}

/// The full id of file `n`.
fn real(p: &Peer, n: u8) -> [u8; 16] {
    let ids = p.store.attachment_ids().unwrap();
    let mut mine = ids.into_iter().filter(|i| i[..11] == [n; 11]);
    mine.next().unwrap_or([n; 16])
}

fn send(p: &Peer, to: Key, atts: Vec<Attachment>) -> [u8; 16] {
    let m = local_send(&p.store, &to, "files", None, atts).unwrap();
    p.m.notify_outbox(&to);
    m.id
}

async fn wait_until(mut cond: impl FnMut() -> bool) {
    tokio::time::timeout(WAIT, async {
        while !cond() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("timed out waiting for condition");
}

fn state(p: &Peer, id: u8) -> Option<AttState> {
    p.store.att_state(&real(p, id)).unwrap()
}

fn att(msg: [u8; 16], id: u8) -> What {
    What::Att { msg, att: [id; 16] }
}

#[tokio::test(flavor = "multi_thread")]
async fn files_transfer_end_to_end() {
    let (a, mut b) = pair().await;
    let files = [data(0, 1), data(CHUNK * 3 + 17, 2), data(5000, 3)];
    let atts: Vec<_> = files
        .iter()
        .enumerate()
        .map(|(i, f)| stage(&a, i as u8 + 1, f))
        .collect();
    let msg = send(&a, b.key(), atts);
    wait_until(|| (1..=3).all(|i| state(&b, i) == Some(AttState::Done))).await;
    for (i, f) in files.iter().enumerate() {
        let id = [i as u8 + 1; 16];
        assert_eq!(b.media.len(&id), Some(f.len() as u64));
        assert_eq!(&b.media.read(&id, 0, f.len() as u64).unwrap(), f);
    }
    // The UI heard about progress and the finished message.
    let mut progressed = false;
    while let Ok(ev) = b.rx.try_recv() {
        if let UiEvent::Progress { msg: m, total, .. } = ev {
            progressed |= m == msg && total > 0;
        }
    }
    assert!(progressed);
    assert_eq!(
        state(&a, 2),
        Some(AttState::Local),
        "the sender's stay local"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn interrupted_fetch_resumes() {
    let (a, b) = pair().await;
    a.m.set_file_pace_for_tests(Some(Duration::from_millis(15)));
    let big = data(3 * 1024 * 1024, 5);
    send(&a, b.key(), vec![stage(&a, 9, &big)]);
    wait_until(|| b.media.stored(&[9; 16]) >= 1024 * 1024).await;
    b.m.cut_files_for_tests();
    a.m.set_file_pace_for_tests(None);
    wait_until(|| state(&b, 9) == Some(AttState::Done)).await;
    assert_eq!(b.media.read(&[9; 16], 0, big.len() as u64).unwrap(), big);
    let served = a.m.served_for_tests();
    assert!(served.len() >= 2, "{served:?}");
    let (_, resumed_at) = served.last().unwrap();
    assert!(
        *resumed_at >= 1024 * 1024 && resumed_at % CHUNK as u64 == 0,
        "{served:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn tampered_file_fails_after_one_retry() {
    let (a, b) = pair().await;
    let mut att = stage(&a, 4, &data(200_000, 7));
    att.hash = [0; 32]; // What arrives won't match what was promised.
    let msg = send(&a, b.key(), vec![att]);
    wait_until(|| state(&b, 4) == Some(AttState::Failed)).await;
    assert_eq!(b.media.len(&[4; 16]), None);
    assert_eq!(b.media.stored(&[4; 16]), 0);
    let gets: Vec<_> =
        a.m.served_for_tests()
            .into_iter()
            .filter(|(id, _)| *id == [4; 16])
            .collect();
    assert_eq!(
        gets,
        vec![([4; 16], 0), ([4; 16], 0)],
        "one retry from the start"
    );

    // Retry asks again.
    b.m.retry_attachment(&msg, &[4; 16]);
    wait_until(|| a.m.served_for_tests().len() >= 3).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn files_only_to_the_messages_contact() {
    let ((sa, ka), (sb, kb), (sc, kc)) = (keys().await, keys().await, keys().await);
    let a = start(sa, &[kb, kc]).await;
    let b = start(sb, &[ka]).await;
    let c = start(sc, &[ka]).await;
    introduce(&a, &b).await;
    introduce(&a, &c).await;
    let msg = send(&a, kb, vec![stage(&a, 6, &data(1000, 9))]);
    wait_until(|| state(&b, 6) == Some(AttState::Done)).await;

    // C is a contact of A, but the message went to B.
    let conn = c
        .node
        .connect_alpn(ka, Some(a.node.local_addr_for_tests().await), FILES_ALPN)
        .await
        .unwrap();
    assert_eq!(files::request(&conn, att(msg, 6), 0).await.unwrap(), None);
    // B can't ask for a file it sent... nor an unknown one.
    let conn = b
        .node
        .connect_alpn(ka, Some(a.node.local_addr_for_tests().await), FILES_ALPN)
        .await
        .unwrap();
    assert_eq!(files::request(&conn, att(msg, 7), 0).await.unwrap(), None);
    assert_eq!(
        files::request(&conn, att(msg, 6), 0).await.unwrap(),
        Some(1000)
    );
    // A stranger can't connect at all.
    let (ss, _) = keys().await;
    let stranger = node(ss).await;
    let conn = stranger
        .connect_alpn(ka, Some(a.node.local_addr_for_tests().await), FILES_ALPN)
        .await;
    match conn {
        Err(_) => {}
        Ok(conn) => assert!(files::request(&conn, att(msg, 6), 0).await.is_err()),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_removes_media() {
    let (a, b) = pair().await;
    a.m.set_file_pace_for_tests(Some(Duration::from_millis(20)));
    let msg = send(&a, b.key(), vec![stage(&a, 8, &data(2 * 1024 * 1024, 3))]);
    wait_until(|| b.media.stored(&[8; 16]) > 0).await;

    // The sender deletes it mid-download: its copy goes and it stops serving it;
    // the receiver drops the message and its half-received file.
    local_delete(&a.store, &msg).unwrap();
    a.m.notify_outbox(&b.key());
    a.m.sweep_media();
    assert_eq!(a.media.len(&[8; 16]), None);
    wait_until(|| b.store.message(&msg).unwrap().is_none()).await;
    wait_until(|| b.media.stored(&[8; 16]) == 0 && b.media.len(&[8; 16]).is_none()).await;
    let conn = b
        .node
        .connect_alpn(
            a.key(),
            Some(a.node.local_addr_for_tests().await),
            FILES_ALPN,
        )
        .await
        .unwrap();
    assert_eq!(files::request(&conn, att(msg, 8), 0).await.unwrap(), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn damaged_source_fails_and_the_queue_moves_on() {
    let (a, b) = pair().await;
    let bad = stage(&a, 8, &data(300_000, 3));
    // The sender's own copy goes bad partway (a damaged disk).
    let path = a._dir.path().join(hex::encode([8u8; 16]));
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[200_000] ^= 0xff;
    std::fs::write(&path, bytes).unwrap();
    send(&a, b.key(), vec![bad]);
    let good = stage(&a, 9, &data(1000, 5));
    send(&a, b.key(), vec![good]);
    // It gives up on the damaged one (Retry is offered) and still gets the next.
    wait_until(|| state(&b, 8) == Some(AttState::Failed)).await;
    wait_until(|| state(&b, 9) == Some(AttState::Done)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn one_download_loop_per_contact() {
    // Contacts added while files are being switched on each get exactly one
    // downloader: two would write the same file at once.
    for _ in 0..5 {
        let store = Arc::new(Store::open_in_memory(&[7; 32]).unwrap());
        let dir = tempfile::tempdir().unwrap();
        let media = Arc::new(MediaStore::open(dir.path(), &[7; 32]).unwrap());
        let n = node(rand::random()).await;
        let (m, _rx) = Messenger::start(n.clone(), store.clone()).await;
        let m = Arc::new(m);
        let added: Vec<Key> = (0..300).map(|_| rand::random()).collect();
        let adder = {
            let (m, store, added) = (m.clone(), store.clone(), added.clone());
            std::thread::spawn(move || {
                for k in added {
                    add(&store, k);
                    m.add_contact_runtime(k);
                }
            })
        };
        m.enable_files(media);
        adder.join().unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        for k in &added {
            assert_eq!(
                m.fetch_loops_for_tests(k),
                1,
                "download loops for one contact"
            );
        }
        n.close().await;
    }
}

// ---- The vault ----

/// Puts `bytes` in `p`'s vault for `to`, saying it's `size` long.
fn put_sized(p: &Peer, to: Key, id: u8, bytes: &[u8], size: u64) {
    let staged = MediaStore::open(&p._dir.path().join("staged"), &[7; 32]).unwrap();
    let (_, hash) = staged.import(&[id; 16], &mut Cursor::new(bytes)).unwrap();
    let item = VaultItem {
        id: [id; 16],
        folder: "Map".into(),
        name: format!("part{id}.rbxl"),
        size,
        hash,
        ts: 1,
        note: String::new(),
        live: None,
    };
    vault::put(&p.store, &p.vault, &staged, &to, &[item], 1).unwrap();
    p.m.vault_changed(&to);
}

fn put(p: &Peer, to: Key, id: u8, bytes: &[u8]) {
    put_sized(p, to, id, bytes, bytes.len() as u64);
}

fn vstate(p: &Peer, id: u8) -> Option<VaultState> {
    let row = p.store.vault_row(&[id; 16]).unwrap();
    row.map(|r| r.state)
}

fn delivered(p: &Peer, id: u8) -> bool {
    p.store.vault_row(&[id; 16]).unwrap().unwrap().delivered
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_files_arrive_by_themselves_and_are_reported() {
    let (a, mut b) = pair().await;
    let files = [data(0, 1), data(CHUNK * 3 + 17, 2)];
    put(&a, b.key(), 1, &files[0]);
    put(&a, b.key(), 2, &files[1]);
    put(&b, a.key(), 3, &data(5000, 3));
    wait_until(|| delivered(&a, 1) && delivered(&a, 2) && delivered(&b, 3)).await;
    for (id, f) in [(1, &files[0]), (2, &files[1])] {
        assert_eq!(vstate(&b, id), Some(VaultState::Done));
        assert_eq!(b.vault.read(&[id; 16], 0, f.len() as u64).unwrap(), *f);
    }
    let mut done = false;
    while let Ok(e) = b.rx.try_recv() {
        done |= matches!(e, UiEvent::VaultProgress { item, done, total, .. }
            if item == [2; 16] && done == total);
    }
    assert!(done, "progress reaches the end");
    // Cleaning up the chat's files leaves the vault's alone.
    b.m.sweep_media();
    assert!(b.vault.len(&[2; 16]).is_some());
    // Taken off A's list and disk, B's copy stays.
    a.store.vault_remove(&[2; 16]).unwrap();
    a.m.vault_changed(&b.key());
    assert_eq!(a.vault.len(&[2; 16]), None);
    wait_until(|| b.store.vault_row(&[2; 16]).unwrap().unwrap().gone).await;
    assert!(b.vault.len(&[2; 16]).is_some());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cut_vault_file_resumes_while_the_chat_goes_on() {
    let (a, b) = pair().await;
    a.m.set_file_pace_for_tests(Some(Duration::from_millis(15)));
    let big = data(6 * 1024 * 1024, 5);
    put(&a, b.key(), 9, &big);
    wait_until(|| b.vault.stored(&[9; 16]) >= 1024 * 1024).await;
    // A photo sent meanwhile doesn't wait for it.
    send(&a, b.key(), vec![stage(&a, 1, &data(1000, 3))]);
    wait_until(|| state(&b, 1) == Some(AttState::Done)).await;
    assert_eq!(vstate(&b, 9), Some(VaultState::Fetching));
    b.m.cut_files_for_tests();
    a.m.set_file_pace_for_tests(None);
    wait_until(|| vstate(&b, 9) == Some(VaultState::Done)).await;
    assert_eq!(b.vault.read(&[9; 16], 0, big.len() as u64).unwrap(), big);
    let served = a.m.served_for_tests();
    let last = served.iter().rfind(|(id, _)| *id == [9; 16]).unwrap();
    assert!(last.1 >= 1024 * 1024, "{served:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_vault_file_removed_midway_leaves_nothing() {
    let (a, b) = pair().await;
    a.m.set_file_pace_for_tests(Some(Duration::from_millis(15)));
    put(&a, b.key(), 9, &data(6 * 1024 * 1024, 5));
    wait_until(|| b.vault.stored(&[9; 16]) >= 1024 * 1024).await;
    a.store.vault_remove(&[9; 16]).unwrap();
    a.m.vault_changed(&b.key());
    wait_until(|| vstate(&b, 9).is_none() && b.vault.stored(&[9; 16]) == 0).await;
    // And the next one still comes.
    a.m.set_file_pace_for_tests(None);
    put(&a, b.key(), 8, &data(1000, 5));
    wait_until(|| vstate(&b, 8) == Some(VaultState::Done)).await;
    assert_eq!(b.vault.stored(&[9; 16]), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn deleting_one_on_its_way_stops_it() {
    let (a, mut b) = pair().await;
    a.m.set_file_pace_for_tests(Some(Duration::from_millis(15)));
    let size = 8 * 1024 * 1024;
    put(&a, b.key(), 9, &data(size, 5));
    wait_until(|| b.vault.stored(&[9; 16]) >= 1024 * 1024).await;
    b.store.vault_remove(&[9; 16]).unwrap();
    b.m.vault_changed(&a.key());
    put(&a, b.key(), 8, &data(1000, 5));
    wait_until(|| vstate(&b, 8) == Some(VaultState::Done)).await;
    assert_eq!(b.vault.stored(&[9; 16]), 0);
    let mut most = 0;
    while let Ok(e) = b.rx.try_recv() {
        if let UiEvent::VaultProgress { item, done, .. } = e {
            if item == [9; 16] {
                most = most.max(done);
            }
        }
    }
    assert!(most < size as u64 / 2, "stopped after {most} bytes");
}

/// Both sides are told, and it goes on by itself.
#[tokio::test(flavor = "multi_thread")]
async fn files_wait_while_the_disk_is_full() {
    let (a, mut b) = pair().await;
    b.free.store(DISK_SPARE + 5999, Ordering::Relaxed);
    let att = stage(&a, 1, &data(6000, 1));
    send(&a, b.key(), vec![att]);
    put(&a, b.key(), 2, &data(7000, 2));
    let want = Held {
        ids: vec![[1; 16], [2; 16]],
        bytes: 13000,
    };
    wait_until(|| b.store.held().as_ref() == Some(&want)).await;
    wait_until(|| a.store.their_disk_full(&b.key())).await;
    let told = |e| matches!(e, UiEvent::Disk);
    assert!(std::iter::from_fn(|| b.rx.try_recv().ok()).any(told));
    // Not failed, and nobody is told who isn't waiting for anything.
    assert_eq!(state(&b, 1), Some(AttState::Fetching));
    assert_eq!(vstate(&b, 2), Some(VaultState::Waiting));
    assert!(!b.store.their_disk_full(&a.key()));
    // What still fits comes.
    let small = stage(&a, 3, &data(500, 3));
    send(&a, b.key(), vec![small]);
    wait_until(|| state(&b, 3) == Some(AttState::Done)).await;

    b.free.store(u64::MAX, Ordering::Relaxed);
    b.m.retry_held();
    wait_until(|| state(&b, 1) == Some(AttState::Done) && delivered(&a, 2)).await;
    wait_until(|| b.store.held().is_none() && !a.store.their_disk_full(&b.key())).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_disk_that_fills_up_on_the_way_isnt_a_failure() {
    let (a, b) = pair().await;
    // Nothing can be written there.
    let part = b
        ._dir
        .path()
        .join("vault")
        .join(format!("{}.part", hex::encode([1; 16])));
    std::fs::create_dir(&part).unwrap();
    wait_until(|| b.m.state(&a.key()) != ConnState::Offline).await;
    b.runs_out.store(true, Ordering::Relaxed);
    put(&a, b.key(), 1, &data(5000, 3));
    wait_until(|| b.store.held().is_some()).await;
    assert_ne!(vstate(&b, 1), Some(VaultState::Failed));
    std::fs::remove_dir(&part).unwrap();
    b.free.store(u64::MAX, Ordering::Relaxed);
    b.m.retry_held();
    wait_until(|| delivered(&a, 1)).await;
}

/// On a full disk it can't even be written down that a download failed.
#[tokio::test(flavor = "multi_thread")]
async fn a_disk_that_cant_be_written_isnt_tried_without_pause() {
    let ((sa, ka), (sb, kb)) = (keys().await, keys().await);
    let a = start(sa, &[kb]).await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("b.db");
    let store = Arc::new(Store::open(&path, &[7; 32]).unwrap());
    store.set_identity(sb);
    add(&store, ka);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(&format!(
        "PRAGMA key = \"x'{}'\";
         CREATE TRIGGER disk_full BEFORE UPDATE ON vault WHEN NEW.state IN ('done', 'failed')
         BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
        hex::encode([7; 32])
    ))
    .unwrap();
    let b = start_with(sb, store).await;
    introduce(&a, &b).await;
    put(&a, b.key(), 1, &data(5000, 3));
    wait_until(|| vstate(&b, 1) == Some(VaultState::Fetching)).await;
    let before = b.looks.load(Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(1)).await;
    let looks = b.looks.load(Ordering::Relaxed) - before;
    assert!(looks < 10, "tried {looks} times in a second");
    // Once there's room again, it comes by itself.
    db.execute_batch("DROP TRIGGER disk_full;").unwrap();
    wait_until(|| delivered(&a, 1)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_files_over_the_limits_wait_for_a_yes() {
    let (a, b) = pair().await;
    // Said to be too big to come by itself (it isn't really there in full).
    put_sized(&a, b.key(), 1, &data(1000, 5), AUTO_FILE + 1);
    // Too little disk for this one, for now.
    b.free.store(DISK_SPARE + 2 * AUTO_FILE, Ordering::Relaxed);
    put(&a, b.key(), 2, &data(2000, 5));
    wait_until(|| vstate(&b, 2).is_some()).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(vstate(&b, 1), Some(VaultState::Waiting));
    assert_eq!(vstate(&b, 2), Some(VaultState::Waiting));
    assert!(a.m.served_for_tests().is_empty());
    b.m.vault_download(&[2; 16]);
    wait_until(|| vstate(&b, 2) == Some(VaultState::Done)).await;
    // The other turns out not to be there: it fails, and can be asked for again.
    b.m.vault_download(&[1; 16]);
    wait_until(|| vstate(&b, 1) == Some(VaultState::Failed)).await;
    let before = a.m.served_for_tests().len();
    b.m.vault_download(&[1; 16]);
    wait_until(|| a.m.served_for_tests().len() > before).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_files_go_only_to_the_person_they_are_for() {
    let ((sa, ka), (sb, kb), (sc, kc)) = (keys().await, keys().await, keys().await);
    let a = start(sa, &[kb, kc]).await;
    let b = start(sb, &[ka]).await;
    let c = start(sc, &[ka]).await;
    let addr = a.node.local_addr_for_tests().await;
    put(&a, kb, 1, &data(1000, 5));
    let what = What::Vault([1; 16]);
    let ask = |p: &Peer| {
        let (n, addr) = (p.node.clone(), addr.clone());
        async move {
            let conn = n.connect_alpn(ka, Some(addr), FILES_ALPN).await.unwrap();
            files::request(&conn, what, 0).await.unwrap()
        }
    };
    assert_eq!(ask(&c).await, None);
    assert_eq!(ask(&b).await, Some(1000));
    a.store.vault_remove(&[1; 16]).unwrap();
    assert_eq!(ask(&b).await, None);
}

// ---- Groups ----

/// A knows B and C, who don't know each other; all three are in a group.
async fn trio() -> ([Peer; 3], Key, tokio::task::JoinHandle<()>) {
    let ((sa, ka), (sb, kb), (sc, kc)) = (keys().await, keys().await, keys().await);
    let a = start(sa, &[kb, kc]).await;
    let b = start(sb, &[ka]).await;
    let c = start(sc, &[ka]).await;
    let hints = meet(&[&a, &b, &c]);
    let g = yakluu_core::group::create(&a.store, "Map team", &[kb, kc])
        .unwrap()
        .id;
    a.m.notify_outbox(&g);
    wait_until(|| {
        [&b, &c]
            .iter()
            .all(|p| p.store.group(&g).unwrap().is_some())
    })
    .await;
    ([a, b, c], g, hints)
}

/// Tells everyone where the others are, for as long as it runs.
fn meet(all: &[&Peer]) -> tokio::task::JoinHandle<()> {
    let nodes: Vec<Node> = all.iter().map(|p| p.node.clone()).collect();
    let hints: Vec<_> = all.iter().map(|p| p.m.addr_hints_for_tests()).collect();
    tokio::spawn(async move {
        loop {
            for n in &nodes {
                let addr = n.local_addr_for_tests().await;
                hints.iter().for_each(|h| h(n.public_key(), addr.clone()));
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
}

fn has(p: &Peer, id: u8, bytes: &[u8]) -> bool {
    state(p, id) == Some(AttState::Done)
        && p.media.read(&real(p, id), 0, bytes.len() as u64).unwrap() == bytes
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_reaches_everyone_in_a_group_once() {
    let ([a, b, mut c], g, hints) = trio().await;
    let bytes = data(CHUNK * 20, 3);
    wait_until(|| c.m.state(&b.key()) == ConnState::Direct).await;
    let att = stage_own(&b, 1, &bytes);
    send(&b, g, vec![att]);
    wait_until(|| has(&a, 1, &bytes) && has(&c, 1, &bytes)).await;
    // B was on, so nobody else was asked.
    assert_eq!(b.m.served_for_tests().len(), 2);
    assert!(a.m.served_for_tests().is_empty() && c.m.served_for_tests().is_empty());
    let mut told = false;
    while let Ok(ev) = c.rx.try_recv() {
        if let UiEvent::Progress { contact, .. } = ev {
            assert_eq!(contact, g);
            told = true;
        }
    }
    assert!(told);
    hints.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_gives_a_file_on_while_its_author_is_off() {
    let ([a, b, c], g, hints) = trio().await;
    c.m.shutdown().await;
    let (bytes, more) = (data(CHUNK * 8, 3), data(CHUNK * 8, 5));
    let atts = vec![stage_own(&b, 1, &bytes), stage_own(&b, 2, &more)];
    let msg = send(&b, g, atts);
    wait_until(|| has(&a, 1, &bytes) && has(&a, 2, &more)).await;
    b.m.shutdown().await;
    // C starts again with what it had, and hears of it all from A.
    let secret = c.secret;
    let old = c.store.clone();
    let c = start_with(secret, old).await;
    hints.abort();
    let again = meet(&[&a, &c]);
    wait_until(|| has(&c, 1, &bytes) && has(&c, 2, &more)).await;
    let served = a.m.served_for_tests();
    assert_eq!(served.len(), 2, "each asked for once: {served:?}");

    // Someone who isn't in the group gets nothing, nor does a contact asking
    // for what was said there.
    let (sd, kd) = keys().await;
    add(&a.store, kd);
    a.m.add_contact_runtime(kd);
    let d = node(sd).await;
    let addr = a.node.local_addr_for_tests().await;
    let conn = d
        .connect_alpn(a.key(), Some(addr), FILES_ALPN)
        .await
        .unwrap();
    let what = What::Att {
        msg,
        att: real(&a, 1),
    };
    assert_eq!(files::request(&conn, what, 0).await.unwrap(), None);
    again.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_member_with_a_bad_copy_doesnt_spoil_the_file() {
    let ([a, b, c], g, hints) = trio().await;
    let (secret, store) = (b.secret, b.store.clone());
    c.m.shutdown().await;
    let bytes = data(CHUNK * 8, 3);
    let one = stage_own(&b, 1, &bytes);
    let msg = send(&b, g, vec![one]);
    wait_until(|| has(&a, 1, &bytes)).await;
    b.m.shutdown().await;
    // A's copy goes bad: right size, wrong bytes.
    let id = real(&a, 1);
    a.media.remove(&id);
    let wrong = data(bytes.len(), 9);
    a.media.import(&id, &mut Cursor::new(&wrong)).unwrap();
    let c = start_with(c.secret, c.store.clone()).await;
    hints.abort();
    let again = meet(&[&a, &c]);
    wait_until(|| !a.m.served_for_tests().is_empty()).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(state(&c, 1), Some(AttState::Fetching), "still wanted");
    assert_eq!(a.m.served_for_tests().len(), 1, "not asked again and again");
    // B comes back, with the real one.
    let b = start_with(secret, store).await;
    b.media.import(&id, &mut Cursor::new(&bytes)).unwrap();
    again.abort();
    let all = meet(&[&a, &b, &c]);
    wait_until(|| has(&c, 1, &bytes)).await;
    assert!(c.store.message(&msg).unwrap().is_some());
    all.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn others_give_a_file_when_its_author_left_the_group() {
    let ([a, b, c], g, hints) = trio().await;
    add(&a.store, b.key());
    let (secret, store) = (c.secret, c.store.clone());
    c.m.shutdown().await;
    let bytes = data(CHUNK * 8, 3);
    let one = stage_own(&b, 1, &bytes);
    send(&b, g, vec![one]);
    wait_until(|| has(&a, 1, &bytes)).await;
    yakluu_core::group::leave(&b.store, &g).unwrap();
    b.m.notify_outbox(&g);
    let in_it = |s: &Store| s.group(&g).unwrap().unwrap().has(&b.key());
    wait_until(|| !in_it(&a.store)).await;
    // C knows B, so they stay connected, but only hears of the file from A.
    for ev in b.store.pending(&c.key()).unwrap() {
        b.store.ack(&c.key(), &ev.id).unwrap();
    }
    add(&store, b.key());
    add(&b.store, c.key());
    b.m.add_contact_runtime(c.key());
    let c = start_with(secret, store).await;
    hints.abort();
    let first = meet(&[&b, &c]);
    wait_until(|| c.m.state(&b.key()) == ConnState::Direct).await;
    first.abort();
    let all = meet(&[&a, &b, &c]);
    wait_until(|| has(&c, 1, &bytes)).await;
    assert_eq!(c.m.state(&b.key()), ConnState::Direct);
    all.abort();
}
