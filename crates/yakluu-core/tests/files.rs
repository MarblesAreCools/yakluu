//! Attachments travelling between two real nodes on localhost (`yakluu/files/1`).

use std::io::Cursor;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use yakluu_core::apply::{local_delete, local_send};
use yakluu_core::files::{self, FILES_ALPN};
use yakluu_core::media::{MediaStore, CHUNK};
use yakluu_core::messenger::{Messenger, UiEvent};
use yakluu_core::{AttState, Attachment, Contact, Key, Store};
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
    node: Node,
    store: Arc<Store>,
    media: Arc<MediaStore>,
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
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(Store::open_in_memory(&[7; 32]).unwrap());
    for k in contacts {
        add(&store, *k);
    }
    let media = Arc::new(MediaStore::open(dir.path(), &[7; 32]).unwrap());
    let node = node(secret).await;
    let (m, rx) = Messenger::start(node.clone(), store.clone()).await;
    m.enable_files(media.clone());
    Peer {
        node,
        store,
        media,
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
    p.store.att_state(&[id; 16]).unwrap()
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
    assert_eq!(
        files::request(&conn, &msg, &[6; 16], 0).await.unwrap(),
        None
    );
    // B can't ask for a file it sent... nor an unknown one.
    let conn = b
        .node
        .connect_alpn(ka, Some(a.node.local_addr_for_tests().await), FILES_ALPN)
        .await
        .unwrap();
    assert_eq!(
        files::request(&conn, &msg, &[7; 16], 0).await.unwrap(),
        None
    );
    assert_eq!(
        files::request(&conn, &msg, &[6; 16], 0).await.unwrap(),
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
        Ok(conn) => assert!(files::request(&conn, &msg, &[6; 16], 0).await.is_err()),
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
    assert_eq!(
        files::request(&conn, &msg, &[8; 16], 0).await.unwrap(),
        None
    );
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
        let (m, _rx) = Messenger::start(n.clone(), store).await;
        let m = Arc::new(m);
        let added: Vec<Key> = (0..300).map(|_| rand::random()).collect();
        let adder = {
            let (m, added) = (m.clone(), added.clone());
            std::thread::spawn(move || {
                for k in added {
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
