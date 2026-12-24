//! Two real nodes on localhost talking through the Messenger.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use yakluu_core::apply::{
    local_delete, local_edit, local_pin, local_react, local_send, set_my_profile_and_broadcast,
};
use yakluu_core::messenger::{ConnState, Messenger, UiEvent};
use yakluu_core::{Contact, Key, MessageStatus, Profile, Store};
use yakluu_net::{NetMode, Node, CHAT_ALPN};

const WAIT: Duration = Duration::from_secs(30);

async fn node(secret: [u8; 32]) -> Node {
    Node::start_with(secret, NetMode::LocalOnlyForTests, vec![CHAT_ALPN.to_vec()])
        .await
        .unwrap()
}

fn mem_store() -> Arc<Store> {
    Arc::new(Store::open_in_memory(&[7; 32]).unwrap())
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
    m: Messenger,
    rx: UnboundedReceiver<UiEvent>,
}

impl Peer {
    fn key(&self) -> Key {
        self.node.public_key()
    }
}

async fn start(secret: [u8; 32], store: Arc<Store>) -> Peer {
    let node = node(secret).await;
    let (m, rx) = Messenger::start(node.clone(), store.clone()).await;
    Peer { node, store, m, rx }
}

async fn introduce(a: &Peer, b: &Peer) {
    a.m.set_addr_hint_for_tests(b.key(), b.node.local_addr_for_tests().await);
    b.m.set_addr_hint_for_tests(a.key(), a.node.local_addr_for_tests().await);
}

/// Two peers that know each other, both online.
async fn pair() -> (Peer, Peer) {
    let (sa, sb): ([u8; 32], [u8; 32]) = (rand::random(), rand::random());
    let (na, nb) = (node(sa).await, node(sb).await);
    let (ka, kb) = (na.public_key(), nb.public_key());
    drop((na, nb));
    let (store_a, store_b) = (mem_store(), mem_store());
    add(&store_a, kb);
    add(&store_b, ka);
    let a = start(sa, store_a).await;
    let b = start(sb, store_b).await;
    introduce(&a, &b).await;
    (a, b)
}

/// Waits until an event matches `f`, returning what `f` returned.
async fn wait_for<T>(
    rx: &mut UnboundedReceiver<UiEvent>,
    mut f: impl FnMut(&UiEvent) -> Option<T>,
) -> T {
    tokio::time::timeout(WAIT, async {
        loop {
            let ev = rx.recv().await.expect("ui channel closed");
            if let Some(t) = f(&ev) {
                return t;
            }
        }
    })
    .await
    .expect("timed out waiting for a UI event")
}

async fn wait_until(mut cond: impl FnMut() -> bool) {
    tokio::time::timeout(WAIT, async {
        while !cond() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("timed out waiting for condition");
}

fn send(p: &Peer, to: Key, body: &str) -> [u8; 16] {
    let m = local_send(&p.store, &to, body, None, vec![]).unwrap();
    p.m.notify_outbox(&to);
    m.id
}

#[tokio::test(flavor = "multi_thread")]
async fn message_delivered_and_status_updates() {
    let (mut a, mut b) = pair().await;
    let id = send(&a, b.key(), "hola");
    let got = wait_for(&mut b.rx, |e| match e {
        UiEvent::Message(m) if m.id == id => Some(m.clone()),
        _ => None,
    })
    .await;
    assert_eq!(got.body, "hola");
    assert!(!got.from_me);
    assert_eq!(got.status, MessageStatus::Received);
    wait_for(&mut a.rx, |e| match e {
        UiEvent::Message(m) if m.id == id && m.status == MessageStatus::Delivered => Some(()),
        _ => None,
    })
    .await;
    assert!(a.store.pending(&b.key()).unwrap().is_empty());
    let state = wait_for(&mut a.rx, |e| match e {
        UiEvent::Connection { state, .. } if *state != ConnState::Connecting => Some(*state),
        _ => None,
    });
    // Already connected, so a Direct state was emitted earlier or will be soon.
    let _ = tokio::time::timeout(Duration::from_secs(5), state).await;
    assert_eq!(a.m.state(&b.key()), ConnState::Direct);
}

#[tokio::test(flavor = "multi_thread")]
async fn outbox_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("a.db");
    let (sa, sb): ([u8; 32], [u8; 32]) = (rand::random(), rand::random());
    let kb = node(sb).await.public_key();
    let ka = node(sa).await.public_key();

    let store_a = Arc::new(Store::open(&db, &[9; 32]).unwrap());
    add(&store_a, kb);
    let a = start(sa, store_a).await;
    let ids: Vec<_> = (0..3).map(|i| send(&a, kb, &format!("m{i}"))).collect();
    drop(a);
    tokio::time::sleep(Duration::from_millis(300)).await;

    let store_a = Arc::new(Store::open(&db, &[9; 32]).unwrap());
    assert_eq!(store_a.pending(&kb).unwrap().len(), 3);
    let a = start(sa, store_a).await;
    let store_b = mem_store();
    add(&store_b, ka);
    let mut b = start(sb, store_b).await;
    introduce(&a, &b).await;

    let mut got = Vec::new();
    while got.len() < 3 {
        let id = wait_for(&mut b.rx, |e| match e {
            UiEvent::Message(m) if !m.from_me => Some(m.id),
            _ => None,
        })
        .await;
        if !got.contains(&id) {
            got.push(id);
        }
    }
    assert_eq!(got, ids);
}

#[tokio::test(flavor = "multi_thread")]
async fn simultaneous_dial_converges() {
    let (a, b) = pair().await;
    for i in 0..20 {
        send(&a, b.key(), &format!("a{i}"));
        send(&b, a.key(), &format!("b{i}"));
    }
    let (ka, kb) = (a.key(), b.key());
    wait_until(|| {
        a.store.messages(&kb, 1000, None).unwrap().len() == 40
            && b.store.messages(&ka, 1000, None).unwrap().len() == 40
    })
    .await;
    wait_until(|| {
        a.store.pending(&kb).unwrap().is_empty() && b.store.pending(&ka).unwrap().is_empty()
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(a.store.messages(&kb, 1000, None).unwrap().len(), 40);
    assert_eq!(b.store.messages(&ka, 1000, None).unwrap().len(), 40);
}

#[tokio::test(flavor = "multi_thread")]
async fn edit_delete_react_pin_sync() {
    let (mut a, mut b) = pair().await;
    let (ka, kb) = (a.key(), b.key());
    let id = send(&a, kb, "first");
    wait_for(&mut b.rx, |e| {
        matches!(e, UiEvent::Message(m) if m.id == id).then_some(())
    })
    .await;

    local_edit(&a.store, &id, "edited").unwrap();
    a.m.notify_outbox(&kb);
    wait_for(&mut b.rx, |e| {
        matches!(e, UiEvent::Message(m) if m.id == id && m.body == "edited" && m.edited)
            .then_some(())
    })
    .await;

    local_react(&b.store, &id, "👍", true).unwrap();
    b.m.notify_outbox(&ka);
    wait_for(&mut a.rx, |e| {
        matches!(e, UiEvent::Message(m) if m.id == id
            && m.reactions.contains(&("👍".to_string(), false)))
        .then_some(())
    })
    .await;

    local_pin(&a.store, &id, true).unwrap();
    a.m.notify_outbox(&kb);
    wait_for(&mut b.rx, |e| {
        matches!(e, UiEvent::Message(m) if m.id == id && m.pinned).then_some(())
    })
    .await;

    local_delete(&a.store, &id).unwrap();
    a.m.notify_outbox(&kb);
    wait_for(&mut b.rx, |e| {
        matches!(e, UiEvent::MessageRemoved { contact, id: rid } if *contact == ka && *rid == id)
            .then_some(())
    })
    .await;
    assert!(b.store.message(&id).unwrap().is_none());
}

/// A 256×256 noisy PNG, close to the 300 KB limit.
fn test_avatar() -> Vec<u8> {
    let mut img = image::RgbImage::new(256, 256);
    for p in img.pixels_mut() {
        *p = image::Rgb(rand::random());
    }
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[tokio::test(flavor = "multi_thread")]
async fn profile_and_avatar_sync() {
    let (a, mut b) = pair().await;
    let avatar = test_avatar();
    assert!(
        avatar.len() > 150 * 1024,
        "avatar should be big: {}",
        avatar.len()
    );
    set_my_profile_and_broadcast(
        &a.store,
        &Profile {
            name: "Alice".into(),
            avatar: Some(avatar.clone()),
        },
    )
    .unwrap();
    a.m.notify_outbox(&b.key());
    let c = wait_for(&mut b.rx, |e| match e {
        UiEvent::Contact(c) if c.name.as_deref() == Some("Alice") => Some(c.clone()),
        _ => None,
    })
    .await;
    assert_eq!(c.avatar, Some(avatar));
}

#[tokio::test(flavor = "multi_thread")]
async fn oversized_frame_is_rejected() {
    let (sa, sb): ([u8; 32], [u8; 32]) = (rand::random(), rand::random());
    let raw = node(sa).await;
    let ka = raw.public_key();
    let store_b = mem_store();
    add(&store_b, ka);
    let mut b = start(sb, store_b).await;

    let conn = raw
        .connect_alpn(
            b.key(),
            Some(b.node.local_addr_for_tests().await),
            CHAT_ALPN,
        )
        .await
        .unwrap();
    let (mut send_s, _recv) = conn.open_bi().await.unwrap();
    send_s
        .write_all(&(50u32 << 20).to_be_bytes())
        .await
        .unwrap();
    send_s.write_all(&[b'x'; 1024]).await.unwrap();
    tokio::time::timeout(WAIT, conn.closed())
        .await
        .expect("receiver should drop the connection");
    drop(raw);

    // The Messenger keeps working: a real peer can still deliver.
    let store_a = mem_store();
    add(&store_a, b.key());
    let a = start(sa, store_a).await;
    introduce(&a, &b).await;
    let id = send(&a, b.key(), "still here");
    wait_for(&mut b.rx, |e| {
        matches!(e, UiEvent::Message(m) if m.id == id).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_peer_rejected() {
    let (_a, mut b) = pair().await;
    let stranger = node(rand::random()).await;
    let conn = stranger
        .connect_alpn(
            b.key(),
            Some(b.node.local_addr_for_tests().await),
            CHAT_ALPN,
        )
        .await
        .unwrap();
    let reason = tokio::time::timeout(WAIT, conn.closed()).await.unwrap();
    assert!(format!("{reason:?}").contains("not paired"), "{reason:?}");
    // Nothing about the stranger reaches the UI.
    let sk = stranger.public_key();
    let leaked = tokio::time::timeout(Duration::from_millis(500), async {
        loop {
            match b.rx.recv().await {
                Some(UiEvent::Connection { contact, .. }) if contact == sk => return true,
                Some(UiEvent::Contact(c)) if c.key == sk => return true,
                Some(_) => continue,
                None => return false,
            }
        }
    })
    .await
    .unwrap_or(false);
    assert!(!leaked);
    assert!(b.store.contact(&sk).unwrap().is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn shutdown_closes_sessions_promptly() {
    let (mut a, mut b) = pair().await;
    let id = send(&a, b.key(), "bye");
    wait_for(&mut b.rx, |e| {
        matches!(e, UiEvent::Message(m) if m.id == id).then_some(())
    })
    .await;
    let ka = a.key();
    a.m.shutdown().await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            match b.rx.recv().await {
                Some(UiEvent::Connection {
                    contact,
                    state: ConnState::Offline,
                }) if contact == ka => return,
                Some(_) => continue,
                None => panic!("channel closed"),
            }
        }
    })
    .await
    .expect("peer should see us go offline within 5 s");
    let _ = &mut a.rx;
}

fn pubkey(secret: &[u8; 32]) -> Key {
    *iroh::SecretKey::from_bytes(secret).public().as_bytes()
}

/// Two secrets where the first one's public key sorts lower (so it dials).
fn ordered_secrets() -> ([u8; 32], [u8; 32]) {
    let (a, b): ([u8; 32], [u8; 32]) = (rand::random(), rand::random());
    if pubkey(&a) < pubkey(&b) {
        (a, b)
    } else {
        (b, a)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_event_is_acked_and_queue_continues() {
    use yakluu_core::wire::{encode, read_frame, Frame};
    use yakluu_core::{Event, EventBody};
    let (sr, sb): ([u8; 32], [u8; 32]) = (rand::random(), rand::random());
    let raw = node(sr).await;
    let store_b = mem_store();
    add(&store_b, raw.public_key());
    let mut b = start(sb, store_b).await;

    let conn = raw
        .connect_alpn(
            b.key(),
            Some(b.node.local_addr_for_tests().await),
            CHAT_ALPN,
        )
        .await
        .unwrap();
    let (mut tx, mut rx) = conn.open_bi().await.unwrap();
    tx.write_all(&encode(&Frame::Hello { version: 2 }).unwrap())
        .await
        .unwrap();
    // An event from a future version this build doesn't understand.
    let future = br#"{"Event":{"id":[9,9,9,9,9,9,9,9,9,9,9,9,9,9,9,9],"ts":1,"body":{"Sticker":{"pack":"cats"}}}}"#;
    tx.write_all(&(future.len() as u32).to_be_bytes())
        .await
        .unwrap();
    tx.write_all(future).await.unwrap();
    let ok_id = [7u8; 16];
    let ev = Event {
        id: ok_id,
        ts: 2,
        body: EventBody::Msg {
            id: ok_id,
            body: "after".into(),
            reply_to: None,
            attachments: vec![],
            preview: None,
            emojis: vec![],
        },
    };
    tx.write_all(&encode(&Frame::Event(ev)).unwrap())
        .await
        .unwrap();

    wait_for(&mut b.rx, |e| {
        matches!(e, UiEvent::Message(m) if m.id == ok_id).then_some(())
    })
    .await;
    let mut acked = Vec::new();
    tokio::time::timeout(WAIT, async {
        while acked.len() < 2 {
            if let Frame::Ack { id } = read_frame(&mut rx).await.unwrap() {
                acked.push(id);
            }
        }
    })
    .await
    .expect("both events should be acked");
    assert_eq!(acked, vec![[9u8; 16], ok_id]);
}

#[tokio::test(flavor = "multi_thread")]
async fn failing_session_backs_off() {
    let (sa, sr) = ordered_secrets();
    let raw = node(sr).await;
    let store_a = mem_store();
    add(&store_a, raw.public_key());
    let a = start(sa, store_a).await;
    a.m.set_addr_hint_for_tests(raw.public_key(), raw.local_addr_for_tests().await);

    // A peer that drops every session at once.
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let c = count.clone();
    let ka = a.key();
    let r = raw.clone();
    let task = tokio::spawn(async move {
        while let Ok((_, conn)) = r.accept_known(|k| *k == ka).await {
            c.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            conn.close(0u32.into(), b"go away");
        }
    });
    tokio::time::sleep(Duration::from_secs(5)).await;
    task.abort();
    let n = count.load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        (1..=4).contains(&n),
        "expected backoff, got {n} connections in 5 s"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn accepting_side_dials_when_it_has_mail() {
    let (sa, sb) = ordered_secrets(); // a dials normally; b only accepts
    let (store_a, store_b) = (mem_store(), mem_store());
    add(&store_a, pubkey(&sb));
    add(&store_b, pubkey(&sa));
    let mut a = start(sa, store_a).await;
    let b = start(sb, store_b).await;
    // a can't find b (no hint), but b knows where a is and has a message waiting.
    b.m.set_addr_hint_for_tests(a.key(), a.node.local_addr_for_tests().await);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let id = send(&b, a.key(), "I'm back");
    let got = tokio::time::timeout(
        Duration::from_secs(5),
        wait_for(&mut a.rx, |e| {
            matches!(e, UiEvent::Message(m) if m.id == id).then_some(())
        }),
    )
    .await;
    assert!(got.is_ok(), "message should arrive within 5 s");
}

/// The desktop app calls these from its UI thread, which has no Tokio runtime.
#[tokio::test(flavor = "multi_thread")]
async fn contact_added_and_message_sent_from_a_plain_thread() {
    let (sa, sb) = (rand::random::<[u8; 32]>(), rand::random::<[u8; 32]>());
    let a = start(sa, mem_store()).await;
    let mut b = start(sb, mem_store()).await;
    let (ka, kb) = (a.key(), b.key());
    add(&a.store, kb);
    add(&b.store, ka);
    let id = std::thread::scope(|s| {
        s.spawn(|| {
            a.m.add_contact_runtime(kb);
            b.m.add_contact_runtime(ka);
            send(&a, kb, "from the ui thread")
        })
        .join()
        .expect("plain thread panicked")
    });
    introduce(&a, &b).await;
    wait_for(&mut b.rx, |ev| match ev {
        UiEvent::Arrived { id: got, .. } if *got == id => Some(()),
        _ => None,
    })
    .await;
}

/// A small picture nobody else has.
fn emoji_png(shade: u8) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(16, 16, image::Rgb([shade, 1, 2]))
        .write_to(&mut out, image::ImageFormat::Png)
        .unwrap();
    out.into_inner()
}

#[tokio::test(flavor = "multi_thread")]
async fn emojis_sync_both_ways_and_follow_changes() {
    let (a, b) = pair().await;
    let (ka, kb) = (a.key(), b.key());
    wait_until(|| a.m.state(&kb) == ConnState::Direct && b.m.state(&ka) == ConnState::Direct).await;
    // Several, so each picture has to be asked for after the one before it.
    for i in 0..5 {
        a.store
            .add_my_emoji(&format!("e{i}"), &emoji_png(i), 1)
            .unwrap();
    }
    b.store.add_my_emoji("dog", &emoji_png(99), 1).unwrap();
    a.m.emojis_changed();
    b.m.emojis_changed();
    wait_until(|| {
        b.store.contact_emojis(&ka).unwrap().len() == 5
            && b.store.missing_emoji_images(&ka).unwrap().is_empty()
            && a.store.contact_emojis(&kb).unwrap().len() == 1
            && a.store.missing_emoji_images(&kb).unwrap().is_empty()
    })
    .await;
    let got = b.store.contact_emojis(&ka).unwrap();
    assert_eq!(
        b.store.emoji_image(&got[3].hash).unwrap().unwrap(),
        emoji_png(3)
    );

    a.store.rename_my_emoji("e0", "zero").unwrap();
    a.store.remove_my_emoji("e1").unwrap();
    a.m.emojis_changed();
    wait_until(|| {
        let names: Vec<_> = b.store.contact_emojis(&ka).unwrap();
        names.len() == 4 && names.iter().any(|e| e.name == "zero")
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn emojis_added_while_apart_arrive_on_connecting() {
    let (sa, sb): ([u8; 32], [u8; 32]) = (rand::random(), rand::random());
    let (store_a, store_b) = (mem_store(), mem_store());
    add(&store_a, pubkey(&sb));
    add(&store_b, pubkey(&sa));
    store_a.add_my_emoji("cat", &emoji_png(5), 1).unwrap();
    // B remembers one that A has since removed.
    store_b
        .set_contact_emojis(
            &pubkey(&sa),
            &[yakluu_core::emoji::EmojiRef {
                name: "gone".into(),
                hash: [3; 32],
            }],
        )
        .unwrap();
    let a = start(sa, store_a).await;
    let mut b = start(sb, store_b).await;
    introduce(&a, &b).await;
    let ka = a.key();
    wait_until(|| {
        let l = b.store.contact_emojis(&ka).unwrap();
        l.len() == 1 && l[0].name == "cat" && b.store.missing_emoji_images(&ka).unwrap().is_empty()
    })
    .await;
    wait_for(&mut b.rx, |e| {
        matches!(e, UiEvent::Emojis { contact, picture: None } if *contact == ka).then_some(())
    })
    .await;
}

/// The page is told what changed: a list or one picture. The list each
/// connection starts with is usually no news.
#[tokio::test(flavor = "multi_thread")]
async fn emoji_news_says_what_changed() {
    use yakluu_core::emoji::{hash_of, EmojiRef};
    use yakluu_core::wire::{encode, Frame};
    let raw = node(rand::random()).await;
    let store_b = mem_store();
    add(&store_b, raw.public_key());
    let mut b = start(rand::random(), store_b).await;
    let addr = b.node.local_addr_for_tests().await;
    let conn = raw
        .connect_alpn(b.key(), Some(addr), CHAT_ALPN)
        .await
        .unwrap();
    let (mut tx, _rx) = conn.open_bi().await.unwrap();
    let pic = emoji_png(1);
    let hash = hash_of(&pic);
    let list = vec![EmojiRef {
        name: "one".into(),
        hash,
    }];
    for f in [
        Frame::Hello { version: 1 },
        Frame::Emojis { list: list.clone() },
        Frame::EmojiImage {
            hash,
            data: Some(pic),
        },
        Frame::Emojis { list },
        Frame::Emojis { list: vec![] },
    ] {
        tx.write_all(&encode(&f).unwrap()).await.unwrap();
    }
    for want in [None, Some(hash), None] {
        let got = wait_for(&mut b.rx, |e| match e {
            UiEvent::Emojis { picture, .. } => Some(*picture),
            _ => None,
        })
        .await;
        assert_eq!(got, want);
    }
    assert!(b
        .store
        .contact_emojis(&raw.public_key())
        .unwrap()
        .is_empty());
}

/// A peer that sends pictures nobody asked for, or the wrong ones, gets nowhere, and
/// can't read pictures that aren't on my list.
#[tokio::test(flavor = "multi_thread")]
async fn emoji_frames_from_a_hostile_peer_are_checked() {
    use yakluu_core::emoji::{hash_of, EmojiRef};
    use yakluu_core::wire::{encode, read_frame, Frame};
    let raw = node(rand::random()).await;
    let ka = raw.public_key();
    let store_b = mem_store();
    add(&store_b, ka);
    let secret = emoji_png(77);
    store_b
        .save_emoji_image(&hash_of(&secret), &secret, yakluu_core::now_ms())
        .unwrap();
    let mine = emoji_png(78);
    store_b.add_my_emoji("mine", &mine, 1).unwrap();
    let b = start(rand::random(), store_b).await;
    let conn = raw
        .connect_alpn(
            b.key(),
            Some(b.node.local_addr_for_tests().await),
            CHAT_ALPN,
        )
        .await
        .unwrap();
    let (mut tx, mut rx) = conn.open_bi().await.unwrap();
    let (one, two, unasked) = (emoji_png(1), emoji_png(2), emoji_png(3));
    let e = |name: &str, d: &[u8]| EmojiRef {
        name: name.into(),
        hash: hash_of(d),
    };
    let mut frames = vec![
        Frame::Hello { version: 1 },
        Frame::EmojiImage {
            hash: hash_of(&unasked),
            data: Some(unasked.clone()),
        },
        Frame::Emojis {
            list: vec![e("one", &one), e("two", &two)],
        },
        // Refused as a whole: the good list above stays.
        Frame::Emojis {
            list: vec![e("../x", &one)],
        },
        Frame::WantEmoji {
            hash: hash_of(&secret),
        },
        Frame::WantEmoji {
            hash: hash_of(&mine),
        },
    ];
    for f in frames.drain(..) {
        tx.write_all(&encode(&f).unwrap()).await.unwrap();
    }
    let mut asked = Vec::new();
    let mut served = Vec::new();
    tokio::time::timeout(WAIT, async {
        while asked.len() < 2 || served.len() < 2 {
            match read_frame(&mut rx).await.unwrap() {
                Frame::WantEmoji { hash } => {
                    asked.push(hash);
                    // The first gets another picture's bytes; it must still ask for the next.
                    let data = Some(two.clone());
                    let f = Frame::EmojiImage { hash, data };
                    tx.write_all(&encode(&f).unwrap()).await.unwrap();
                }
                Frame::EmojiImage { hash, data } => served.push((hash, data)),
                _ => {}
            }
        }
    })
    .await
    .expect("asks for both pictures and answers both requests");
    assert_eq!(asked, [hash_of(&one), hash_of(&two)]);
    assert_eq!(
        served,
        [(hash_of(&secret), None), (hash_of(&mine), Some(mine))]
    );
    wait_until(|| b.store.emoji_image(&hash_of(&two)).unwrap().is_some()).await;
    assert_eq!(b.store.emoji_image(&hash_of(&one)).unwrap(), None);
    assert_eq!(b.store.emoji_image(&hash_of(&unasked)).unwrap(), None);
    assert_eq!(b.store.contact_emojis(&ka).unwrap().len(), 2);
}

fn vault_item(n: u8, name: &str) -> yakluu_core::vault::VaultItem {
    yakluu_core::vault::VaultItem {
        id: [n; 16],
        folder: "Map".into(),
        name: name.into(),
        size: 3,
        hash: [n; 32],
        ts: 1,
        note: "for tonight".into(),
        live: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_lists_sync_both_ways_and_follow_changes() {
    use yakluu_core::vault::VaultState;
    let (a, mut b) = pair().await;
    let (ka, kb) = (a.key(), b.key());
    wait_until(|| a.m.state(&kb) == ConnState::Direct && b.m.state(&ka) == ConnState::Direct).await;
    // More than one batch from A, one from B with the same name.
    let many: Vec<_> = (0..250u128)
        .map(|n| yakluu_core::vault::VaultItem {
            id: (n + 1).to_be_bytes(),
            ..vault_item(1, "map.rbxl")
        })
        .collect();
    assert!(a.store.vault_add(&kb, &many, 1).unwrap());
    a.m.vault_changed(&kb);
    assert!(b
        .store
        .vault_add(&ka, &[vault_item(200, "map.rbxl")], 1)
        .unwrap());
    b.m.vault_changed(&ka);
    wait_until(|| {
        b.store.vault_rows(Some(&ka)).unwrap().len() == 251
            && a.store.vault_rows(Some(&kb)).unwrap().len() == 251
    })
    .await;
    let added = wait_for(&mut b.rx, |e| match e {
        UiEvent::Vault { contact, added } if *contact == ka => Some(*added),
        _ => None,
    })
    .await;
    assert_eq!(added, 250);

    // B has the first in full: A hears about it, then takes it off. B's copy stays.
    b.store
        .vault_set_state(&many[0].id, VaultState::Done)
        .unwrap();
    b.m.vault_changed(&ka);
    wait_until(|| a.store.vault_row(&many[0].id).unwrap().unwrap().delivered).await;
    a.store.vault_remove(&many[0].id).unwrap();
    a.store.vault_remove(&many[1].id).unwrap();
    a.m.vault_changed(&kb);
    wait_until(|| b.store.vault_row(&many[1].id).unwrap().is_none()).await;
    assert!(b.store.vault_row(&many[0].id).unwrap().unwrap().gone);
}

/// A shared folder is announced once, its files aren't, and lists go both ways
/// only while the other side may edit.
#[tokio::test(flavor = "multi_thread")]
async fn a_game_is_played_across() {
    use yakluu_core::game::{local_move, local_start};
    let (a, mut b) = pair().await;
    let (ka, kb) = (a.key(), b.key());
    let (m, _) = local_start(&a.store, &kb, "🎮 Chess", "{}").unwrap();
    a.m.notify_outbox(&kb);
    let start = wait_for(&mut b.rx, |e| match e {
        UiEvent::Move { contact, game, mv } if *contact == ka && *game == m.id => Some(mv.clone()),
        _ => None,
    })
    .await;
    assert_eq!((start.n, start.data.as_str()), (0, "{}"));
    local_move(&b.store, &m.id, 1, "e4").unwrap();
    b.m.notify_outbox(&ka);
    wait_until(|| a.store.moves(&m.id).unwrap().len() == 2).await;
    // And a note that isn't kept.
    a.m.play(&m.id, "left");
    let note = wait_for(&mut b.rx, |e| match e {
        UiEvent::Play { from, game, data } => Some((*from, *game, data.clone())),
        _ => None,
    })
    .await;
    assert_eq!(note, (ka, m.id, "left".into()));
    assert_eq!(b.store.moves(&m.id).unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn live_folders_and_their_lists_sync() {
    use yakluu_core::live::{LiveRow, LiveState, Version};
    let (a, mut b) = pair().await;
    let (ka, kb) = (a.key(), b.key());
    let id = [5; 16];
    let share = LiveRow {
        id,
        contact: kb,
        mine: true,
        name: "Lobby".into(),
        can_edit: false,
        root: Some("/a/Lobby".into()),
        ts: 1,
        held: false,
        ended: false,
    };
    a.store.live_share(&share).unwrap();
    let state = |n: usize| LiveState {
        version: Version {
            hash: Some([n as u8; 32]),
            edits: [1, 0],
        },
        ..Default::default()
    };
    // More than one frame of them.
    for n in 0..450 {
        a.store
            .live_put(&id, &format!("{n}.txt"), Some(&state(n)))
            .unwrap();
    }
    let item = yakluu_core::vault::VaultItem {
        live: Some(id),
        ..vault_item(1, "1.txt")
    };
    a.store.vault_add(&kb, &[item], 1).unwrap();
    a.m.vault_changed(&kb);
    let added = wait_for(&mut b.rx, |e| match e {
        UiEvent::Vault { contact, added } if *contact == ka => Some(*added),
        _ => None,
    })
    .await;
    assert_eq!(added, 1);
    wait_until(|| b.store.live_theirs(&id).unwrap().len() == 450).await;
    let row = b.store.live_row(&id).unwrap().unwrap();
    assert_eq!((row.mine, row.can_edit, row.root), (false, false, None));
    // The file itself is no news: only the folder was.
    wait_until(|| b.store.vault_row(&[1; 16]).unwrap().is_some()).await;
    while let Ok(e) = b.rx.try_recv() {
        assert!(!matches!(e, UiEvent::Vault { added: 1.., .. }), "{e:?}");
    }

    // Kept here and changed: they hear of it once they let me edit and I say so.
    b.store.live_set_root(&id, Some("/b/Lobby")).unwrap();
    b.store.live_put(&id, "new.txt", Some(&state(9))).unwrap();
    b.m.vault_changed(&ka);
    a.store.live_set_edit(&id, true).unwrap();
    a.m.vault_changed(&kb);
    wait_until(|| b.store.live_row(&id).unwrap().unwrap().held).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(a.store.live_theirs(&id).unwrap().is_empty());
    b.store.live_release(&id).unwrap();
    b.m.vault_changed(&ka);
    wait_until(|| a.store.live_theirs(&id).unwrap().contains_key("new.txt")).await;

    a.store.live_remove(&id).unwrap();
    a.m.vault_changed(&kb);
    wait_until(|| b.store.live_row(&id).unwrap().unwrap().ended).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn vault_items_added_while_apart_arrive_on_connecting() {
    let (sa, sb): ([u8; 32], [u8; 32]) = (rand::random(), rand::random());
    let (store_a, store_b) = (mem_store(), mem_store());
    add(&store_a, pubkey(&sb));
    add(&store_b, pubkey(&sa));
    // B remembers one that A has since taken off, and one that B has in full.
    let (old, kept) = (vault_item(1, "old.png"), vault_item(2, "kept.png"));
    store_b
        .vault_merge(&pubkey(&sa), &[old, kept.clone()], 1)
        .unwrap();
    store_b
        .vault_set_state(&[2; 16], yakluu_core::vault::VaultState::Done)
        .unwrap();
    store_a
        .vault_add(&pubkey(&sb), &[kept, vault_item(3, "new.png")], 1)
        .unwrap();
    let a = start(sa, store_a).await;
    let b = start(sb, store_b).await;
    introduce(&a, &b).await;
    wait_until(|| {
        b.store.vault_row(&[3; 16]).unwrap().is_some()
            && b.store.vault_row(&[1; 16]).unwrap().is_none()
            && a.store.vault_row(&[2; 16]).unwrap().unwrap().delivered
    })
    .await;
    assert!(!a.store.vault_row(&[3; 16]).unwrap().unwrap().delivered);
}

/// Bad lists are refused whole, and a contact sees only what's meant for them.
#[tokio::test(flavor = "multi_thread")]
async fn vault_frames_from_a_hostile_peer_are_checked() {
    use yakluu_core::vault::VaultItem;
    use yakluu_core::wire::{encode, read_frame, Frame};
    let raw = node(rand::random()).await;
    let ka = raw.public_key();
    let other = [9; 32];
    let store_b = mem_store();
    add(&store_b, ka);
    store_b
        .vault_add(&other, &[vault_item(50, "secret.txt")], 1)
        .unwrap();
    let mut b = start(rand::random(), store_b).await;
    let conn = raw
        .connect_alpn(
            b.key(),
            Some(b.node.local_addr_for_tests().await),
            CHAT_ALPN,
        )
        .await
        .unwrap();
    let (mut tx, mut rx) = conn.open_bi().await.unwrap();
    let list = |items: Vec<VaultItem>, more| Frame::Vault { items, more };
    // 90 at a time, different ones each time: more than a list may hold.
    let flood = |batch: u128| -> Vec<_> {
        (0..90)
            .map(|n| VaultItem {
                id: (batch * 90 + n + 5000).to_be_bytes(),
                ..vault_item(1, "x")
            })
            .collect()
    };
    let mut frames = vec![
        Frame::Hello { version: 1 },
        list(vec![vault_item(1, "good.txt")], false),
        list(vec![vault_item(2, "..\\..\\evil.exe")], false),
        list(vec![vault_item(3, "a"), vault_item(3, "b")], false),
        // Somebody else's item isn't theirs to replace or to mark delivered.
        list(
            vec![vault_item(1, "good.txt"), vault_item(50, "fake")],
            false,
        ),
        Frame::VaultHave {
            ids: vec![[50; 16]],
        },
    ];
    frames.extend((0..20).map(|n| list(flood(n), n < 19)));
    // Last, so everything before it has been handled once it shows.
    frames.push(list(
        vec![vault_item(1, "good.txt"), vault_item(4, "last.txt")],
        false,
    ));
    for f in &frames {
        tx.write_all(&encode(f).unwrap()).await.unwrap();
    }
    wait_until(|| b.store.vault_row(&[4; 16]).unwrap().is_some()).await;
    assert_eq!(b.store.vault_rows(Some(&ka)).unwrap().len(), 2);
    // Only the two good lists ever changed anything.
    let mut news = Vec::new();
    while let Ok(e) = b.rx.try_recv() {
        if let UiEvent::Vault { added, .. } = e {
            news.push(added);
        }
    }
    assert_eq!(news, [1, 1]);
    let secret = b.store.vault_row(&[50; 16]).unwrap().unwrap();
    assert_eq!(secret.item.name, "secret.txt");
    assert!(!secret.delivered);
    // My list for them is empty: the other contact's file isn't mentioned.
    let first = tokio::time::timeout(WAIT, async {
        loop {
            if let Frame::Vault { items, .. } = read_frame(&mut rx).await.unwrap() {
                return items;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(first, []);
}
