//! Keeps a chat session open with every contact and reports changes to the UI.
//!
//! For each contact, the side with the bytewise-lower key dials and retries with
//! backoff; the other side only accepts. A newer connection replaces an older one.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use iroh::endpoint::Connection;
use iroh::EndpointAddr;
use serde::Serialize;
use tokio::sync::{mpsc, Notify};
use tokio::task::AbortHandle;
use yakluu_net::{path_of, Node, PathKind, CHAT_ALPN};

use crate::apply::trim;
use crate::emoji::EmojiHash;
use crate::files::{Files, FreeSpace, Lane, VaultFiles, What, FILES_ALPN};
use crate::game::{Move, MAX_MOVE};
use crate::media::MediaStore;
use crate::model::{now_ms, AttId, Contact, Key, Message, MsgId};
use crate::store::Store;
use crate::sync::run_sync;
use crate::vault::VaultId;

const BACKOFF_MIN: Duration = Duration::from_secs(2);
const BACKOFF_MAX: Duration = Duration::from_secs(15);
/// A session shorter than this counts as a failure, so reconnects back off.
const HEALTHY: Duration = Duration::from_secs(10);
/// How often the accepting side may try one dial of its own.
const POKE_COOLDOWN: Duration = Duration::from_secs(10);
const PATH_POLL: Duration = Duration::from_secs(2);
const DAILY: Duration = Duration::from_secs(24 * 3600);
/// How often to look for people there's no reason to talk to any more.
const PEERS_POLL: Duration = Duration::from_secs(60);
const CLOSE_CODE: u32 = 0;
/// Downloads also look for work this often, in case a wake-up was missed.
const FETCH_POLL: Duration = Duration::from_secs(30);
/// Wait after a failed download connection before trying again.
const FETCH_RETRY: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // Short-lived, and mostly messages anyway.
pub enum UiEvent {
    Message(Message),
    /// Sent right after `Message` when a message arrived for the first time.
    Arrived {
        contact: Key,
        id: MsgId,
    },
    MessageRemoved {
        contact: Key,
        id: MsgId,
    },
    Contact(Contact),
    Connection {
        contact: Key,
        state: ConnState,
    },
    /// A contact's custom emoji changed, or (`picture`) one of the pictures arrived.
    Emojis {
        contact: Key,
        picture: Option<EmojiHash>,
    },
    /// A group's name, people or my place in it changed.
    Group {
        id: Key,
    },
    /// Something in the vault with a contact changed; `added` of theirs are new.
    Vault {
        contact: Key,
        added: u32,
    },
    /// Someone made a move in a game in this chat.
    Move {
        contact: Key,
        game: MsgId,
        mv: Move,
    },
    /// A note from someone in a fast game.
    Play {
        from: Key,
        game: MsgId,
        data: String,
    },
    /// Files began or stopped waiting because a disk is full, mine or a contact's.
    Disk,
    /// A vault file on its way, in either direction (at most ~5 a second).
    VaultProgress {
        contact: Key,
        item: VaultId,
        done: u64,
        total: u64,
    },
    /// An attachment on its way, in either direction (at most ~5 a second).
    Progress {
        contact: Key,
        msg: MsgId,
        att: AttId,
        done: u64,
        total: u64,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnState {
    Offline,
    Connecting,
    Direct,
    Relay,
}

pub type UiTx = mpsc::UnboundedSender<UiEvent>;

struct Session {
    gen: u64,
    started: Instant,
    conn: Connection,
    task: AbortHandle,
}

/// Closes a session's connection and reports its end when the task finishes,
/// panics or is aborted.
struct SessionEnd {
    shared: Arc<Shared>,
    conn: Connection,
    contact: Key,
    gen: u64,
}

impl Drop for SessionEnd {
    fn drop(&mut self) {
        self.conn.close(CLOSE_CODE.into(), b"session ended");
        self.shared.session_ended(self.contact, self.gen);
    }
}

struct ContactRt {
    /// Tells a peer that was dropped and came back from its old self.
    gen: u64,
    outbox: Arc<Notify>,
    wake: Arc<Notify>,
    hint: Option<EndpointAddr>,
    session: Option<Session>,
    state: ConnState,
    last_poke: Option<Instant>,
    /// A download loop was started for this contact (only ever one).
    fetching: bool,
    /// The same for vault files.
    vaulting: bool,
    /// Download loops running for this contact, for tests.
    fetchers: usize,
}

impl ContactRt {
    fn new(gen: u64) -> Self {
        ContactRt {
            gen,
            outbox: Arc::new(Notify::new()),
            wake: Arc::new(Notify::new()),
            hint: None,
            session: None,
            fetching: false,
            vaulting: false,
            fetchers: 0,
            state: ConnState::Offline,
            last_poke: None,
        }
    }

    fn live_conn(&self) -> Option<Connection> {
        self.session
            .as_ref()
            .filter(|s| s.conn.close_reason().is_none())
            .map(|s| s.conn.clone())
    }
}

struct Shared {
    node: Node,
    store: Arc<Store>,
    ui: UiTx,
    /// Contacts, and people in my groups.
    contacts: Mutex<HashMap<Key, ContactRt>>,
    /// Told when the people to talk to may have changed, or there may be something
    /// queued for any of them.
    passed: Arc<Notify>,
    tasks: Mutex<Vec<AbortHandle>>,
    next_gen: AtomicU64,
    /// Set once by `enable_files`.
    files: OnceLock<Arc<Files>>,
    /// Lets callers on threads without a runtime (the app's UI thread) start tasks.
    rt: tokio::runtime::Handle,
}

/// Runs in the background until dropped.
pub struct Messenger {
    shared: Arc<Shared>,
}

fn state_of(conn: &Connection) -> ConnState {
    match path_of(conn) {
        PathKind::Relay => ConnState::Relay,
        _ => ConnState::Direct,
    }
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Key, ContactRt>> {
        self.contacts.lock().expect("contacts lock")
    }

    fn spawn<F>(&self, fut: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let h = self.rt.spawn(fut);
        let mut tasks = self.tasks.lock().expect("tasks lock");
        tasks.retain(|t| !t.is_finished());
        tasks.push(h.abort_handle());
    }

    fn is_known(&self, key: &Key) -> bool {
        self.lock().contains_key(key)
    }

    fn set_state(&self, contact: Key, state: ConnState) {
        let mut contacts = self.lock();
        if let Some(rt) = contacts.get_mut(&contact) {
            self.set_state_locked(rt, contact, state);
        }
    }

    fn set_state_locked(&self, rt: &mut ContactRt, contact: Key, state: ConnState) {
        if rt.state != state {
            rt.state = state;
            let _ = self.ui.send(UiEvent::Connection { contact, state });
        }
    }

    /// Starts a session on `conn`, replacing any older one with `contact`.
    fn install(self: &Arc<Self>, contact: Key, conn: Connection, dialer: bool) {
        let gen = self.next_gen.fetch_add(1, Ordering::Relaxed);
        let state = state_of(&conn);
        {
            let mut contacts = self.lock();
            let Some(rt) = contacts.get_mut(&contact) else {
                conn.close(CLOSE_CODE.into(), b"removed");
                return;
            };
            // Both sides dialed at once: the usual dialer keeps its own fresh
            // session. An older one may be dead (the peer restarted), so it is replaced.
            let i_dial = self.node.public_key() < contact;
            let fresh = rt
                .session
                .as_ref()
                .is_some_and(|s| s.conn.close_reason().is_none() && s.started.elapsed() < HEALTHY);
            if i_dial && !dialer && fresh {
                conn.close(CLOSE_CODE.into(), b"duplicate");
                return;
            }
            // Spawned while holding the lock, so the task can't report its end
            // before its session is recorded.
            let me = self.clone();
            let c = conn.clone();
            let outbox = rt.outbox.clone();
            let passed = self.passed.clone();
            let task = self.rt.spawn(async move {
                // Ends the session even if sync panics or the task is aborted.
                let _end = SessionEnd {
                    shared: me.clone(),
                    conn: c.clone(),
                    contact,
                    gen,
                };
                let _ = run_sync(
                    c.clone(),
                    dialer,
                    me.store.clone(),
                    contact,
                    me.ui.clone(),
                    outbox,
                    passed,
                )
                .await;
            });
            let new = Session {
                gen,
                started: Instant::now(),
                conn,
                task: task.abort_handle(),
            };
            if let Some(old) = rt.session.replace(new) {
                old.task.abort();
                old.conn.close(CLOSE_CODE.into(), b"replaced");
            }
            // Set under the lock, so a session that already ended can't be shown as online.
            self.set_state_locked(rt, contact, state);
        }
        if let Some(f) = self.files.get() {
            f.set_online(&contact, true);
            f.wake(&contact);
        }
    }

    fn session_ended(&self, contact: Key, gen: u64) {
        {
            let mut contacts = self.lock();
            let Some(rt) = contacts.get_mut(&contact) else {
                return;
            };
            if rt.session.as_ref().is_none_or(|s| s.gen != gen) {
                return;
            }
            rt.session = None;
            rt.wake.notify_one();
            self.set_state_locked(rt, contact, ConnState::Offline);
        }
        if let Some(f) = self.files.get() {
            f.set_online(&contact, false);
        }
    }

    /// Whether the peer is still the one a loop was started for.
    fn is_current(&self, key: &Key, gen: u64) -> bool {
        self.lock().get(key).is_some_and(|rt| rt.gen == gen)
    }

    fn add(self: &Arc<Self>, key: Key) {
        let gen = self.next_gen.fetch_add(1, Ordering::Relaxed);
        {
            let mut contacts = self.lock();
            if contacts.contains_key(&key) {
                return;
            }
            contacts.insert(key, ContactRt::new(gen));
        }
        self.start_fetch(key, Lane::Chat);
        self.start_fetch(key, Lane::Vault);
        if self.node.public_key() < key {
            let me = self.clone();
            self.spawn(async move { me.dial_loop(key, gen).await });
        }
    }

    /// Stops talking to someone.
    fn drop_peer(&self, key: &Key) {
        let Some(mut rt) = self.lock().remove(key) else {
            return;
        };
        self.set_state_locked(&mut rt, *key, ConnState::Offline);
        rt.wake.notify_one();
        if let Some(s) = rt.session.take() {
            s.task.abort();
            s.conn.close(CLOSE_CODE.into(), b"removed");
        }
        if let Some(f) = self.files.get() {
            f.forget(key);
        }
    }

    /// Talks to the people the store says to, and no others. Someone who's out of
    /// every group is kept until they have what's still queued for them.
    fn sync_peers(self: &Arc<Self>) {
        // Read first: someone added meanwhile is in the store before they're here.
        let known: Vec<Key> = self.lock().keys().copied().collect();
        let (Ok(peers), Ok(queued)) = (self.store.peers(), self.store.queued_for()) else {
            return;
        };
        for k in known {
            if !peers.contains(&k) && !queued.contains(&k) {
                self.drop_peer(&k);
            }
        }
        for k in peers {
            self.add(k);
        }
    }

    /// After something was queued for people in a group, or its people changed.
    async fn passed_loop(self: Arc<Self>) {
        let mut tick = tokio::time::interval(PEERS_POLL);
        loop {
            tokio::select! {
                _ = self.passed.notified() => {}
                _ = tick.tick() => {}
            }
            self.sync_peers();
            for k in self.store.queued_for().unwrap_or_default() {
                if let Some(rt) = self.lock().get(&k) {
                    rt.outbox.notify_waiters();
                    rt.wake.notify_one();
                }
                self.poke(k);
            }
        }
    }

    /// The accepting side normally waits to be dialed. When it has messages
    /// waiting and no session, it tries one dial of its own, at most every 10 s.
    fn poke(self: &Arc<Self>, peer: Key) {
        if self.node.public_key() < peer {
            return; // The dial loop already handles this contact.
        }
        let hint = {
            let mut contacts = self.lock();
            let Some(rt) = contacts.get_mut(&peer) else {
                return;
            };
            if rt.live_conn().is_some() || rt.last_poke.is_some_and(|t| t.elapsed() < POKE_COOLDOWN)
            {
                return;
            }
            rt.last_poke = Some(Instant::now());
            rt.hint.clone()
        };
        let me = self.clone();
        self.spawn(async move {
            if let Ok(conn) = me.node.connect_alpn(peer, hint, CHAT_ALPN).await {
                let idle = me
                    .lock()
                    .get(&peer)
                    .is_some_and(|rt| rt.live_conn().is_none());
                if idle {
                    me.install(peer, conn, true);
                } else {
                    conn.close(CLOSE_CODE.into(), b"duplicate");
                }
            }
        });
    }

    async fn dial_loop(self: Arc<Self>, peer: Key, gen: u64) {
        let mut backoff = BACKOFF_MIN;
        let mut connected_at: Option<Instant> = None;
        loop {
            let (live, hint, wake) = {
                let contacts = self.lock();
                let Some(rt) = contacts.get(&peer).filter(|rt| rt.gen == gen) else {
                    return;
                };
                (rt.live_conn(), rt.hint.clone(), rt.wake.clone())
            };
            // It may have ended before we got here to see it.
            let was_live = live.is_some();
            if let Some(conn) = live {
                conn.closed().await;
            }
            let lasted = connected_at.take().map(|t| t.elapsed());
            if was_live || lasted.is_some() {
                // A session that died quickly is a failure: wait before redialing.
                if lasted.is_some_and(|t| t < HEALTHY) {
                    tokio::time::sleep(backoff).await;
                    backoff = (backoff * 2).min(BACKOFF_MAX);
                } else {
                    backoff = BACKOFF_MIN;
                }
                continue;
            }
            if self
                .lock()
                .get(&peer)
                .is_some_and(|rt| rt.state == ConnState::Offline)
            {
                self.set_state(peer, ConnState::Connecting);
            }
            match self.node.connect_alpn(peer, hint, CHAT_ALPN).await {
                Ok(conn) if !self.is_current(&peer, gen) => {
                    conn.close(CLOSE_CODE.into(), b"removed");
                    return;
                }
                Ok(conn) => {
                    connected_at = Some(Instant::now());
                    self.install(peer, conn, true);
                }
                Err(_) => {
                    self.set_state(peer, ConnState::Offline);
                    tokio::select! {
                        _ = tokio::time::sleep(backoff) => {}
                        _ = wake.notified() => {}
                    }
                    backoff = (backoff * 2).min(BACKOFF_MAX);
                }
            }
        }
    }

    async fn accept_loop(self: Arc<Self>) {
        loop {
            let me = self.clone();
            match self.node.accept_known(move |k| me.is_known(k)).await {
                Ok((peer, conn)) => self.install(peer, conn, false),
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            }
        }
    }

    async fn path_loop(self: Arc<Self>) {
        let mut tick = tokio::time::interval(PATH_POLL);
        loop {
            tick.tick().await;
            let mut contacts = self.lock();
            for (k, rt) in contacts.iter_mut() {
                let state = match rt.live_conn() {
                    Some(conn) => state_of(&conn),
                    None if matches!(rt.state, ConnState::Direct | ConnState::Relay) => {
                        ConnState::Offline
                    }
                    None => continue,
                };
                self.set_state_locked(rt, *k, state);
            }
        }
    }

    /// Starts one of the contact's download loops once files are on, unless it runs already.
    /// `add` and `enable_files` can both get here for a contact added at start.
    fn start_fetch(self: &Arc<Self>, key: Key, lane: Lane) {
        let ready = self
            .files
            .get()
            .is_some_and(|f| lane == Lane::Chat || f.vault.get().is_some());
        if !ready {
            return;
        }
        let gen = {
            let mut contacts = self.lock();
            let Some(rt) = contacts.get_mut(&key) else {
                return;
            };
            let gen = rt.gen;
            let running = match lane {
                Lane::Chat => &mut rt.fetching,
                Lane::Vault => &mut rt.vaulting,
            };
            if std::mem::replace(running, true) {
                return;
            }
            gen
        };
        let me = self.clone();
        self.spawn(async move { me.fetch_loop(key, gen, lane).await });
    }

    /// Downloads `peer`'s files, oldest first, one at a time, whenever there is
    /// something to fetch and the peer can be reached.
    async fn fetch_loop(self: Arc<Self>, peer: Key, gen: u64, lane: Lane) {
        let Some(files) = self.files.get().cloned() else {
            return;
        };
        let wake = files.wake_handle(&peer, lane);
        if let Some(rt) = self.lock().get_mut(&peer).filter(|_| lane == Lane::Chat) {
            rt.fetchers += 1;
        }
        let mut tried: Vec<What> = Vec::new();
        while self.is_current(&peer, gen) {
            let queue = files.queue(&peer, lane);
            // Still there: how it ended couldn't be written down (a full disk).
            let stuck = queue.iter().any(|w| tried.contains(w));
            tried = if stuck { vec![] } else { queue.clone() };
            if stuck {
                tokio::select! {
                    _ = wake.notified() => {}
                    _ = tokio::time::sleep(FETCH_RETRY) => {}
                }
                continue;
            }
            if queue.is_empty() {
                tokio::select! {
                    _ = wake.notified() => {}
                    _ = tokio::time::sleep(FETCH_POLL) => {}
                }
                continue;
            }
            let conn = match files.conn_for(&peer, lane) {
                Some(c) => Some(c),
                None => {
                    let hint = self.lock().get(&peer).and_then(|rt| rt.hint.clone());
                    match self.node.connect_alpn(peer, hint, FILES_ALPN).await {
                        Ok(c) => {
                            files.keep_conn(peer, lane, c.clone());
                            Some(c)
                        }
                        Err(_) => None,
                    }
                }
            };
            let mut lost = conn.is_none();
            if let Some(conn) = conn {
                for what in queue {
                    if files.fetch_one(&conn, &peer, &what).await.is_err() {
                        lost = true;
                        break;
                    }
                    if lane == Lane::Vault {
                        // Tells them it's here.
                        if let Some(rt) = self.lock().get(&peer) {
                            rt.outbox.notify_waiters();
                        }
                    }
                }
            }
            if lost {
                tried.clear();
                tokio::select! {
                    _ = wake.notified() => {}
                    _ = tokio::time::sleep(FETCH_RETRY) => {}
                }
            }
        }
    }

    /// Accepts file connections from contacts and serves them.
    async fn serve_files(
        self: Arc<Self>,
        mut incoming: mpsc::UnboundedReceiver<(Key, Connection)>,
    ) {
        while let Some((peer, conn)) = incoming.recv().await {
            if let Some(f) = self.files.get().cloned() {
                self.spawn(f.serve(peer, conn));
            }
        }
    }

    /// Passes events on to the app, noticing the ones that matter for files.
    /// Keeps going if the app stops listening: downloads still need the wake-ups.
    async fn relay(self: Arc<Self>, mut rx: mpsc::UnboundedReceiver<UiEvent>, out: UiTx) {
        while let Some(ev) = rx.recv().await {
            if let Some(f) = self.files.get() {
                match &ev {
                    UiEvent::Arrived { contact, .. } => f.wake_chat(contact),
                    UiEvent::MessageRemoved { .. } => f.sweep(),
                    UiEvent::Vault { contact, .. } => {
                        f.sweep_vault();
                        f.wake(contact);
                    }
                    // Whoever it's from is told.
                    UiEvent::Disk => {
                        for rt in self.lock().values() {
                            rt.outbox.notify_waiters();
                        }
                    }
                    _ => {}
                }
            }
            let _ = out.send(ev);
        }
    }

    async fn trim_loop(self: Arc<Self>) {
        let mut tick = tokio::time::interval(DAILY);
        loop {
            tick.tick().await;
            let _ = self
                .store
                .sweep_emoji_images(now_ms() - DAILY.as_millis() as i64);
            let groups = self.store.groups().unwrap_or_default();
            let mut chats: Vec<Key> = self.lock().keys().copied().collect();
            chats.extend(groups.iter().map(|g| g.id));
            for k in chats {
                if let Ok(removed) = trim(&self.store, &k, now_ms(), true) {
                    for id in removed {
                        let _ = self.ui.send(UiEvent::MessageRemoved { contact: k, id });
                    }
                }
            }
        }
    }
}

impl Messenger {
    /// Starts sessions with every stored contact. `node` must speak `CHAT_ALPN`.
    pub async fn start(
        node: Node,
        store: Arc<Store>,
    ) -> (Messenger, mpsc::UnboundedReceiver<UiEvent>) {
        let (out, rx) = mpsc::unbounded_channel();
        let (ui, inner) = mpsc::unbounded_channel();
        let shared = Arc::new(Shared {
            node,
            store: store.clone(),
            ui,
            contacts: Mutex::new(HashMap::new()),
            passed: Arc::new(Notify::new()),
            tasks: Mutex::new(Vec::new()),
            next_gen: AtomicU64::new(0),
            files: OnceLock::new(),
            rt: tokio::runtime::Handle::current(),
        });
        shared.spawn(shared.clone().relay(inner, out));
        for k in store.peers().unwrap_or_default() {
            shared.add(k);
        }
        // The last news for someone who left may still be waiting for them.
        for k in store.queued_for().unwrap_or_default() {
            shared.add(k);
            shared.poke(k);
        }
        shared.spawn(shared.clone().passed_loop());
        shared.spawn(shared.clone().accept_loop());
        shared.spawn(shared.clone().path_loop());
        shared.spawn(shared.clone().trim_loop());
        (Messenger { shared }, rx)
    }

    /// Sends what was newly queued for a contact, or for a group's members, now,
    /// connecting if needed.
    pub fn notify_outbox(&self, chat: &Key) {
        if let Some(rt) = self.shared.lock().get(chat) {
            rt.outbox.notify_waiters();
            rt.wake.notify_one();
        } else {
            return self.notify_all();
        }
        self.shared.poke(*chat);
    }

    /// The same for everyone. Also after a group I made or changed.
    pub fn notify_all(&self) {
        self.shared.passed.notify_one();
    }

    /// Sends and receives vault files, keeping their bytes in `media`. `free` tells
    /// how much disk space is left there. Call once, right after `enable_files`.
    pub fn enable_vault(&self, media: Arc<MediaStore>, free: FreeSpace) {
        let s = &self.shared;
        let Some(files) = s.files.get() else { return };
        if files.vault.set(VaultFiles { media, free }).is_err() {
            return;
        }
        files.sweep_vault();
        let keys: Vec<Key> = s.lock().keys().copied().collect();
        for k in keys {
            s.start_fetch(k, Lane::Vault);
        }
    }

    /// Downloads a vault file that didn't come by itself, or failed.
    pub fn vault_download(&self, id: &VaultId) {
        if let Some(f) = self.shared.files.get() {
            f.vault_download(id);
        }
    }

    /// Sends a note about a fast game to everyone in its chat who's here now.
    pub fn play(&self, game: &MsgId, data: &str) {
        let s = &self.shared;
        let Ok(Some(m)) = s.store.message(game) else {
            return;
        };
        if data.len() > MAX_MOVE {
            return;
        }
        let here = |(k, rt): (&Key, &ContactRt)| {
            let outbox = rt.outbox.clone();
            rt.session.is_some().then_some((*k, outbox))
        };
        let here: Vec<_> = s.lock().iter().filter_map(here).collect();
        for (k, outbox) in here {
            if s.store.in_chat(&m.contact, &k).unwrap_or(false) {
                s.store.put_play(&k, *game, data.to_string());
                outbox.notify_waiters();
            }
        }
    }

    /// Looks again whether there's room for the files that wait for it.
    pub fn retry_held(&self) {
        if let Some(f) = self.shared.files.get() {
            f.wake_all();
        }
    }

    /// The vault with `contact` changed here: tells them if they're connected,
    /// else when they connect, and deletes the bytes of what was removed.
    pub fn vault_changed(&self, contact: &Key) {
        if let Some(f) = self.shared.files.get() {
            f.sweep_vault();
            // There may be room for more now, or something came back.
            f.wake(contact);
        }
        self.notify_outbox(contact);
    }

    /// Tells everyone who's connected about my new emoji list; the others get it
    /// when they connect.
    pub fn emojis_changed(&self) {
        for rt in self.shared.lock().values() {
            rt.outbox.notify_waiters();
        }
    }

    /// Sends and receives attachments, keeping their bytes in `media`. The node
    /// must speak `FILES_ALPN`. Call once, right after `start`.
    pub fn enable_files(&self, media: Arc<MediaStore>) {
        let s = &self.shared;
        let files = Arc::new(Files::new(s.store.clone(), media, s.ui.clone()));
        if s.files.set(files.clone()).is_err() {
            return;
        }
        files.sweep();
        for (k, rt) in s.lock().iter() {
            if rt.live_conn().is_some() {
                files.set_online(k, true);
            }
        }
        let weak: Weak<Shared> = Arc::downgrade(s);
        let incoming = s.node.route(FILES_ALPN, move |k| {
            weak.upgrade().is_some_and(|s| s.is_known(k))
        });
        s.spawn(s.clone().serve_files(incoming));
        let keys: Vec<Key> = s.lock().keys().copied().collect();
        for k in keys {
            s.start_fetch(k, Lane::Chat);
        }
    }

    /// Asks again for an attachment that couldn't be received.
    pub fn retry_attachment(&self, msg: &MsgId, att: &AttId) {
        let Some(f) = self.shared.files.get() else {
            return;
        };
        if let Ok(Some(m)) = self.shared.store.message(msg) {
            f.retry(&m.contact, att);
            let _ = self.shared.ui.send(UiEvent::Message(m));
        }
    }

    /// Tells the app (and the file cleanup) about messages removed here without
    /// a delete, such as old ones dropped by sending past the limit.
    pub fn report_removed(&self, contact: &Key, ids: &[MsgId]) {
        for id in ids {
            let _ = self.shared.ui.send(UiEvent::MessageRemoved {
                contact: *contact,
                id: *id,
            });
        }
    }

    /// Deletes files that no message has any more (after deleting messages here).
    pub fn sweep_media(&self) {
        if let Some(f) = self.shared.files.get() {
            f.sweep();
        }
    }

    /// Sends files slowly (a pause after each piece), for tests.
    pub fn set_file_pace_for_tests(&self, pace: Option<Duration>) {
        if let Some(f) = self.shared.files.get() {
            f.set_pace(pace);
        }
    }

    /// Every file request served: (attachment, offset), for tests.
    pub fn served_for_tests(&self) -> Vec<(AttId, u64)> {
        self.shared
            .files
            .get()
            .map(|f| f.served())
            .unwrap_or_default()
    }

    /// How many download loops run for `contact`, for tests.
    pub fn fetch_loops_for_tests(&self, contact: &Key) -> usize {
        self.shared.lock().get(contact).map_or(0, |rt| rt.fetchers)
    }

    /// Drops the download connections, as a network hiccup would, for tests.
    pub fn cut_files_for_tests(&self) {
        if let Some(f) = self.shared.files.get() {
            f.cut();
        }
    }

    /// Starts talking to a contact added while running. With someone from a group
    /// that starts afresh, for what they held back until now.
    pub fn add_contact_runtime(&self, key: Key) {
        let conn = self.shared.lock().get(&key).and_then(|rt| rt.live_conn());
        if let Some(c) = conn {
            c.close(CLOSE_CODE.into(), b"now a contact");
        }
        self.shared.add(key);
    }

    /// Whether `key` may connect, for tests.
    pub fn knows_for_tests(&self, key: &Key) -> bool {
        self.shared.is_known(key)
    }

    /// Sets addresses while the messenger runs, for tests where people meet later.
    pub fn addr_hints_for_tests(&self) -> impl Fn(Key, EndpointAddr) + Send + 'static {
        let shared = self.shared.clone();
        move |key, addr| {
            if let Some(rt) = shared.lock().get_mut(&key) {
                if rt.hint.replace(addr).is_none() {
                    rt.wake.notify_one();
                }
            }
        }
    }

    /// The current connection state with `contact`.
    pub fn state(&self, contact: &Key) -> ConnState {
        self.shared
            .lock()
            .get(contact)
            .map_or(ConnState::Offline, |rt| rt.state)
    }

    pub fn set_addr_hint_for_tests(&self, key: Key, addr: EndpointAddr) {
        if let Some(rt) = self.shared.lock().get_mut(&key) {
            rt.hint = Some(addr);
            rt.wake.notify_one();
        }
    }
}

impl Messenger {
    /// Stops every task and closes each session, telling peers we're leaving.
    fn stop(&self) {
        let tasks: Vec<_> = self
            .shared
            .tasks
            .lock()
            .expect("tasks lock")
            .drain(..)
            .collect();
        for h in tasks {
            h.abort();
        }
        // Take the sessions out first: aborting runs SessionEnd, which takes the lock.
        let sessions: Vec<Session> = self
            .shared
            .lock()
            .values_mut()
            .filter_map(|rt| rt.session.take())
            .collect();
        for s in sessions {
            s.task.abort();
            s.conn.close(CLOSE_CODE.into(), b"shutdown");
        }
    }

    /// Stops everything and closes the network endpoint, waiting at most 2 s
    /// for peers to hear about it. For quitting the app.
    pub async fn shutdown(&self) {
        self.stop();
        let _ = tokio::time::timeout(Duration::from_secs(2), self.shared.node.close()).await;
    }
}

impl Drop for Messenger {
    fn drop(&mut self) {
        self.stop();
    }
}
