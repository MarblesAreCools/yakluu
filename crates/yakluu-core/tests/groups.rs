//! Group chats between real nodes on localhost.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use yakluu_core::apply::{local_delete, local_edit, local_send};
use yakluu_core::game;
use yakluu_core::group::{self, GroupId, Standing};
use yakluu_core::messenger::{Messenger, UiEvent};
use yakluu_core::wire::{encode, read_frame, Frame};
use yakluu_core::{Contact, Event, EventBody, Key, MessageStatus, Profile, Store};
use yakluu_net::{NetMode, Node, CHAT_ALPN};

const WAIT: Duration = Duration::from_secs(30);

struct Peer {
    secret: [u8; 32],
    node: Node,
    store: Arc<Store>,
    m: Messenger,
    rx: UnboundedReceiver<UiEvent>,
}

async fn node(secret: [u8; 32]) -> Node {
    Node::start_with(secret, NetMode::LocalOnlyForTests, vec![CHAT_ALPN.to_vec()])
        .await
        .unwrap()
}

async fn start(secret: [u8; 32], store: Arc<Store>) -> Peer {
    let node = node(secret).await;
    let (m, rx) = Messenger::start(node.clone(), store.clone()).await;
    Peer {
        secret,
        node,
        store,
        m,
        rx,
    }
}

impl Peer {
    fn key(&self) -> Key {
        self.node.public_key()
    }

    fn send(&self, chat: &Key, text: &str) -> [u8; 16] {
        let m = local_send(&self.store, chat, text, None, vec![]).unwrap();
        self.m.notify_outbox(chat);
        m.id
    }

    fn texts(&self, chat: &Key) -> Vec<String> {
        let l = self.store.messages(chat, 100, None).unwrap();
        l.into_iter().map(|m| m.body).collect()
    }

    async fn stop(self) -> ([u8; 32], Arc<Store>) {
        self.m.shutdown().await;
        (self.secret, self.store)
    }
}

fn add(store: &Store, key: Key, name: &str) {
    let c = Contact {
        key,
        nickname: None,
        name: Some(name.into()),
        avatar: None,
        added_at: 0,
    };
    store.add_contact(&c).unwrap();
}

fn store(secret: [u8; 32], name: &str) -> Arc<Store> {
    let s = Store::open_in_memory(&[7; 32]).unwrap();
    s.set_identity(secret);
    let name = name.into();
    s.set_my_profile(&Profile { name, avatar: None }).unwrap();
    Arc::new(s)
}

async fn until(what: &str, mut cond: impl FnMut() -> bool) {
    tokio::time::timeout(WAIT, async {
        while !cond() {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting until {what}"));
}

/// Tells everyone where everyone is, again and again: people meet in a group.
fn introduce(all: &[&Peer]) -> tokio::task::JoinHandle<()> {
    let nodes: Vec<Node> = all.iter().map(|p| p.node.clone()).collect();
    let ms: Vec<_> = all.iter().map(|p| p.m.addr_hints_for_tests()).collect();
    tokio::spawn(async move {
        loop {
            for n in &nodes {
                let addr = n.local_addr_for_tests().await;
                for hint in &ms {
                    hint(n.public_key(), addr.clone());
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
}

/// A knows B and C, who don't know each other.
async fn three() -> [Peer; 3] {
    let secrets: [[u8; 32]; 3] = rand::random();
    let names = ["Marco", "Sofía", "Pablo"];
    let stores: Vec<_> = (0..3).map(|i| store(secrets[i], names[i])).collect();
    let keys: Vec<Key> = stores.iter().map(|s| s.me().unwrap()).collect();
    for i in 1..3 {
        add(&stores[0], keys[i], names[i]);
        add(&stores[i], keys[0], names[0]);
    }
    let mut out = vec![];
    for (i, s) in stores.into_iter().enumerate() {
        out.push(start(secrets[i], s).await);
    }
    out.try_into().ok().unwrap()
}

/// A makes a group with the others, and everyone has it.
async fn grouped(a: &Peer, others: &[&Peer]) -> GroupId {
    let who: Vec<Key> = others.iter().map(|p| p.key()).collect();
    let g = group::create(&a.store, "Map team", &who).unwrap().id;
    a.m.notify_outbox(&g);
    for p in others {
        until("the group is there", || {
            p.store.group(&g).unwrap().is_some()
        })
        .await;
    }
    g
}

#[tokio::test(flavor = "multi_thread")]
async fn everyone_in_a_group_talks() {
    let [a, mut b, c] = three().await;
    let hints = introduce(&[&a, &b, &c]);
    let g = grouped(&a, &[&b, &c]).await;
    let id = b.send(&g, "hi all");
    for p in [&a, &c] {
        until("it arrives", || p.texts(&g) == ["hi all"]).await;
    }
    until("everyone confirmed", || {
        let m = b.store.message(&id).unwrap().unwrap();
        m.status == MessageStatus::Delivered && b.store.waiting_for(&id).unwrap().is_empty()
    })
    .await;
    c.send(&g, "hola");
    until("the answer arrives", || {
        a.texts(&g).len() == 2 && b.texts(&g).len() == 2
    })
    .await;
    // The app hears about the group, and about messages under the group's id.
    let mut heard = (false, false, false);
    while let Ok(ev) = b.rx.try_recv() {
        match ev {
            UiEvent::Group { id } => heard.0 |= id == g,
            UiEvent::Arrived { contact, .. } => heard.1 |= contact == g,
            UiEvent::Message(m) => heard.2 |= m.contact == g && m.from == Some(c.key()),
            _ => {}
        }
    }
    assert_eq!(heard, (true, true, true));
    hints.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_passed_on_while_its_author_is_off() {
    let [a, b, c] = three().await;
    let hints = introduce(&[&a, &b, &c]);
    let g = grouped(&a, &[&b, &c]).await;
    let (secret, store_c) = c.stop().await;
    let id = b.send(&g, "see you");
    until("A has it", || a.texts(&g) == ["see you"]).await;
    let m = b.store.message(&id).unwrap().unwrap();
    assert_ne!(m.status, MessageStatus::Delivered, "C hasn't got it");
    let only_c = [store_c.me().unwrap()];
    until("A has said so", || {
        b.store.waiting_for(&id).unwrap() == only_c
    })
    .await;
    b.stop().await;
    // It would go on telling A where C was before.
    hints.abort();
    let c = start(secret, store_c).await;
    let more = introduce(&[&a, &c]);
    until("C has it from A", || c.texts(&g) == ["see you"]).await;
    more.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn edits_and_deletes_reach_everyone() {
    let [a, mut b, c] = three().await;
    let hints = introduce(&[&a, &b, &c]);
    let g = grouped(&a, &[&b, &c]).await;
    let (x, y) = (a.send(&g, "one"), a.send(&g, "two"));
    until("both arrive", || {
        b.texts(&g).len() == 2 && c.texts(&g).len() == 2
    })
    .await;
    local_edit(&a.store, &x, "uno").unwrap();
    local_delete(&a.store, &y).unwrap();
    a.m.notify_outbox(&g);
    for p in [&b, &c] {
        until("the changes arrive", || p.texts(&g) == ["uno"]).await;
    }
    let gone = tokio::time::timeout(WAIT, async {
        loop {
            if let Some(UiEvent::MessageRemoved { contact, id }) = b.rx.recv().await {
                return (contact, id);
            }
        }
    });
    assert_eq!(gone.await.unwrap(), (g, y), "removed from the group's chat");
    hints.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn someone_removed_is_told_and_then_cut_off() {
    let [a, b, c] = three().await;
    let hints = introduce(&[&a, &b, &c]);
    let g = grouped(&a, &[&b, &c]).await;
    c.send(&g, "all here");
    until("everyone is connected", || b.texts(&g).len() == 1).await;
    group::remove(&a.store, &g, &b.key()).unwrap();
    a.m.notify_outbox(&g);
    until("B knows", || {
        b.store.group(&g).unwrap().unwrap().standing == Standing::Out
    })
    .await;
    // B and C share nothing any more, so they stop talking to each other.
    until("C let go of B", || !c.m.knows_for_tests(&b.key())).await;
    until("B let go of C", || !b.m.knows_for_tests(&c.key())).await;
    a.send(&g, "without B");
    until("C has it", || c.texts(&g).len() == 2).await;
    assert_eq!(b.texts(&g).len(), 1);
    // Contacts stay.
    assert!(a.m.knows_for_tests(&b.key()));
    hints.abort();
}

/// A bare connection to `p`, for saying things the app wouldn't.
async fn raw(secret: [u8; 32], p: &Peer, frames: Vec<Frame>) -> (Node, Vec<Frame>) {
    let n = node(secret).await;
    let addr = p.node.local_addr_for_tests().await;
    let conn = n
        .connect_alpn(p.key(), Some(addr), CHAT_ALPN)
        .await
        .unwrap();
    let (mut tx, mut rx) = conn.open_bi().await.unwrap();
    for f in &frames {
        tx.write_all(&encode(f).unwrap()).await.unwrap();
    }
    let mut got = vec![];
    let _ = tokio::time::timeout(Duration::from_secs(2), async {
        while let Ok(f) = read_frame(&mut rx).await {
            got.push(f);
        }
    })
    .await;
    (n, got)
}

fn is_group(f: &Frame) -> bool {
    matches!(f, Frame::Event(e) if matches!(e.body, EventBody::Group(_)))
}

#[tokio::test(flavor = "multi_thread")]
async fn an_older_app_gets_group_news_once_it_understands() {
    let secret: [u8; 32] = rand::random();
    let old = store(secret, "Sofía").me().unwrap();
    let sa: [u8; 32] = rand::random();
    let store_a = store(sa, "Marco");
    add(&store_a, old, "Sofía");
    let a = start(sa, store_a).await;
    let g = group::create(&a.store, "Map team", &[old]).unwrap().id;
    a.send(&old, "just us two");
    let (n, got) = raw(secret, &a, vec![Frame::Hello { version: 1 }]).await;
    assert!(got.iter().any(|f| matches!(f, Frame::Event(_))));
    assert!(!got.iter().any(is_group), "it would be thrown away");
    n.close().await;
    a.m.notify_outbox(&g);
    let (n, got) = raw(secret, &a, vec![Frame::Hello { version: 2 }]).await;
    assert!(got.iter().any(is_group));
    n.close().await;
    // The same for games: until then they see the text, and nothing is lost.
    let before = got.iter().filter(|f| is_group(f)).count();
    for chat in [g, old] {
        game::local_start(&a.store, &chat, "🎮 Chess", "{}").unwrap();
        a.m.notify_outbox(&chat);
    }
    let moves = |got: &[Frame]| {
        let own =
            |f: &&Frame| matches!(f, Frame::Event(e) if matches!(e.body, EventBody::Move { .. }));
        let in_group = got.iter().filter(|f| is_group(f)).count();
        (in_group - before, got.iter().filter(own).count())
    };
    let (n, got) = raw(secret, &a, vec![Frame::Hello { version: 2 }]).await;
    assert_eq!(moves(&got), (1, 0));
    n.close().await;
    let (_n, got) = raw(secret, &a, vec![Frame::Hello { version: 3 }]).await;
    assert_eq!(moves(&got), (2, 1));
}

#[tokio::test(flavor = "multi_thread")]
async fn being_in_a_group_together_isnt_being_contacts() {
    let [a, b, c] = three().await;
    let hints = introduce(&[&a, &b, &c]);
    let g = grouped(&a, &[&b, &c]).await;
    c.send(&g, "hi");
    until("they talk", || b.texts(&g).len() == 1).await;
    let (secret, store_c) = c.stop().await;
    let id = [8; 16];
    let private = EventBody::Msg {
        id,
        body: "psst".into(),
        reply_to: None,
        attachments: vec![],
        preview: None,
        emojis: vec![],
    };
    let ev = Event {
        id,
        ts: 1,
        body: private,
    };
    let item = yakluu_core::vault::VaultItem {
        id: [1; 16],
        folder: String::new(),
        name: "junk.zip".into(),
        size: 10,
        hash: [0; 32],
        ts: 1,
        note: String::new(),
        live: None,
    };
    let frames = vec![
        Frame::Hello { version: 2 },
        Frame::Vault {
            items: vec![item],
            more: false,
        },
        Frame::Event(ev),
    ];
    let (n, got) = raw(secret, &b, frames).await;
    let ck = store_c.me().unwrap();
    assert_eq!(b.store.message(&id).unwrap(), None);
    assert_eq!(b.store.vault_rows(Some(&ck)).unwrap().len(), 0);
    let acked = got
        .iter()
        .any(|f| matches!(f, Frame::Ack { id: i } if *i == id));
    assert!(!acked, "it waits with its sender until they're contacts");
    n.close().await;

    // B adds C, who had written to B: now it comes through.
    add(&store_c, b.key(), "Sofía");
    let c = start(secret, store_c).await;
    hints.abort(); // It still says where C used to be.
    let more = introduce(&[&a, &b, &c]);
    c.send(&g, "back");
    until("they talk again", || b.texts(&g).len() == 2).await;
    c.send(&b.key(), "just you");
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(b.texts(&c.key()).is_empty());
    add(&b.store, c.key(), "Pablo");
    b.m.add_contact_runtime(c.key());
    until("it comes through", || b.texts(&c.key()) == ["just you"]).await;
    more.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_waits_until_i_add_them() {
    let [a, b, c] = three().await;
    let hints = introduce(&[&a, &b, &c]);
    grouped(&a, &[&b, &c]).await;
    // B adds C from there and makes a group; C hasn't added B.
    add(&b.store, c.key(), "Pablo");
    b.m.add_contact_runtime(c.key());
    let g = group::create(&b.store, "Sofía's", &[a.key(), c.key()])
        .unwrap()
        .id;
    b.m.notify_outbox(&g);
    let id = b.send(&g, "are you there?");
    until("A has it", || a.texts(&g).len() == 1).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(b.store.waiting_for(&id).unwrap(), [c.key()]);
    let m = b.store.message(&id).unwrap().unwrap();
    assert_eq!(m.status, MessageStatus::Waiting);

    add(&c.store, b.key(), "Sofía");
    c.m.add_contact_runtime(b.key());
    until("C has it", || c.texts(&g) == ["are you there?"]).await;
    until("B knows", || b.store.waiting_for(&id).unwrap().is_empty()).await;
    hints.abort();
}
