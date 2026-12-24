//! App state: startup, the running messenger, and the shapes sent to the UI.

use crate::emojis::EmojiRefView;
use crate::gifs::Gifs;
use crate::links::{PreviewView, Previews};
use crate::net::{Fetch, FetchFuture, HttpFetch};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::Serialize;
use tokio::sync::{broadcast, mpsc::UnboundedReceiver};
use yakluu_call::{CallEvent, Calls, CALL_ALPN};
use yakluu_core::files::FILES_ALPN;
use yakluu_core::media::MediaStore;
use yakluu_core::messenger::{ConnState, Messenger, UiEvent};
use yakluu_core::vault::MAX_VAULT_FILE;
use yakluu_core::{Contact, Key, Message, MessageStatus, Store, StoreError};
use yakluu_net::{safety_number, ContactCode, KeyStore, NetMode, Node, CHAT_ALPN};
use yakluu_remote::REMOTE_ALPN;

use crate::media::{attachment_view, AttachmentView, Staging};
use crate::push::{HttpSender, Pusher};
use crate::remote::Remote;
use crate::unread::{self, ViewerId, Viewers};

/// How many UI events a slow screen may fall behind before it misses some.
const EVENT_BACKLOG: usize = 1024;

pub const KEYCHAIN_SERVICE: &str = "app.yakluu.desktop";
pub const DB_FILE: &str = "yakluu.db";
/// Attachments, encrypted; and files waiting to be sent.
pub const MEDIA_DIR: &str = "media";
pub const STAGING_DIR: &str = "staging";
/// Favorite and uploaded GIFs (encrypted like attachments).
pub const GIFS_DIR: &str = "gifs";
/// The vault's files, and ones being added (encrypted like attachments).
pub const VAULT_DIR: &str = "vault";
pub const VAULT_STAGING_DIR: &str = "vault-staging";
const FIRST_RUN_MARKER: &str = "how-it-works-seen";

const KEYCHAIN_ERROR: &str =
    "YaKluu couldn't open the system keychain, so it can't unlock your messages. Allow keychain access and restart the app.";
const KEY_MISSING: &str =
    "Your message database couldn't be unlocked: its key is missing from the keychain. Your messages were not deleted.";
const IDENTITY_MISSING: &str =
    "Your YaKluu identity is missing from the keychain, so YaKluu can't connect as you. Your messages were not deleted.";

pub struct Running {
    pub node: Node,
    pub store: Arc<Store>,
    pub messenger: Messenger,
    /// Web Push to paired phones; None if it couldn't be set up.
    pub pusher: Option<Arc<Pusher>>,
    pub media: Arc<MediaStore>,
    pub staging: Staging,
    /// The vault's bytes, and those of files being added.
    pub vault: Arc<MediaStore>,
    pub vault_staged: MediaStore,
    pub live: crate::live::Live,
    pub calls: Calls,
    /// Fetches from the web (link previews, GIFs).
    fetch: std::sync::Mutex<Arc<dyn Fetch>>,
    /// Link previews fetched lately, waiting to be sent.
    pub previews: Previews,
    /// Favorite and uploaded GIFs' bytes.
    pub gif_files: MediaStore,
    /// The latest GIF search results.
    pub gifs: Gifs,
    gif_key: std::sync::Mutex<Option<String>>,
    /// Taken once by the shell's call-event loop.
    call_events: std::sync::Mutex<Option<UnboundedReceiver<CallEvent>>>,
}

/// Stands in when the web fetcher couldn't be made: every fetch fails.
struct NoFetch(String);

impl Fetch for NoFetch {
    fn get<'a>(&'a self, _url: &'a str, _max: usize) -> FetchFuture<'a> {
        let e = self.0.clone();
        Box::pin(async move { Err(e) })
    }
}

pub struct AppCore {
    pub data_dir: PathBuf,
    pub running: Option<Running>,
    pub startup_error: Option<String>,
    pub warning: Option<String>,
    /// Which chat each screen (this window, paired phones) is looking at.
    pub viewers: Viewers,
    /// Every UI event, for the window and for paired phones.
    events: broadcast::Sender<UiEventView>,
    /// Paired phones and the pairing offer.
    pub remote: Remote,
}

/// Loads a 32-byte key, creating it only if `may_create`. Keychain failures are errors.
fn load_key(store: &dyn KeyStore, may_create: bool, missing: &str) -> Result<[u8; 32], String> {
    match store.load() {
        Ok(Some(k)) => Ok(k),
        Ok(None) if may_create => {
            let k: [u8; 32] = rand::random();
            store.save(&k).map_err(|_| KEYCHAIN_ERROR.to_string())?;
            Ok(k)
        }
        Ok(None) => Err(missing.to_string()),
        Err(_) => Err(KEYCHAIN_ERROR.to_string()),
    }
}

impl AppCore {
    /// Starts everything. Any keychain, database or network failure ends up in
    /// `startup_error`; nothing panics and the database file is never touched.
    pub async fn start(
        data_dir: &Path,
        db_keys: &dyn KeyStore,
        id_keys: &dyn KeyStore,
        mode: NetMode,
    ) -> (AppCore, Option<UnboundedReceiver<UiEvent>>) {
        let mut core = AppCore {
            data_dir: data_dir.to_path_buf(),
            running: None,
            startup_error: None,
            warning: None,
            viewers: Viewers::default(),
            events: broadcast::channel(EVENT_BACKLOG).0,
            remote: Remote::default(),
        };
        match Self::start_inner(data_dir, db_keys, id_keys, mode, &core.remote).await {
            Ok((running, rx)) => {
                core.running = Some(running);
                (core, Some(rx))
            }
            Err(e) => {
                core.startup_error = Some(e);
                (core, None)
            }
        }
    }

    async fn start_inner(
        data_dir: &Path,
        db_keys: &dyn KeyStore,
        id_keys: &dyn KeyStore,
        mode: NetMode,
        remote: &Remote,
    ) -> Result<(Running, UnboundedReceiver<UiEvent>), String> {
        std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
        let db_path = data_dir.join(DB_FILE);
        // A database without its key must never be replaced by a fresh one.
        let db_key = load_key(db_keys, !db_path.exists(), KEY_MISSING)?;
        let secret = load_key(id_keys, !db_path.exists(), IDENTITY_MISSING)?;
        let store = Store::open(&db_path, &db_key).map_err(|e| match e {
            StoreError::WrongKey => e.to_string(),
            other => format!("Your message database couldn't be opened: {other}"),
        })?;
        // Signs what I say in groups.
        store.set_identity(secret);
        let store = Arc::new(store);
        let files_error = |e: std::io::Error| format!("Couldn't open the attachments folder: {e}");
        let media =
            Arc::new(MediaStore::open(&data_dir.join(MEDIA_DIR), &db_key).map_err(files_error)?);
        let me = store.me().expect("the identity was just set");
        let staging =
            Staging::open(&data_dir.join(STAGING_DIR), &db_key, me).map_err(files_error)?;
        let gif_files = MediaStore::open(&data_dir.join(GIFS_DIR), &db_key).map_err(files_error)?;
        let open_vault = |dir: &str| {
            MediaStore::open(&data_dir.join(dir), &db_key)
                .map(|m| m.with_limit(MAX_VAULT_FILE))
                .map_err(|e| format!("Couldn't open the vault folder: {e}"))
        };
        let vault = Arc::new(open_vault(VAULT_DIR)?);
        let vault_staged = open_vault(VAULT_STAGING_DIR)?;
        // Left over if the app closed while adding files.
        vault_staged.sweep(&HashSet::new());
        let alpns = vec![
            CHAT_ALPN.to_vec(),
            REMOTE_ALPN.to_vec(),
            FILES_ALPN.to_vec(),
            CALL_ALPN.to_vec(),
        ];
        let node = Node::start_with(secret, mode, alpns)
            .await
            .map_err(|e| format!("Couldn't start networking: {e}"))?;
        // Before the messenger starts accepting, so phones never reach the chat loop.
        remote.listen(&node, store.clone());
        let (messenger, rx) = Messenger::start(node.clone(), store.clone()).await;
        messenger.enable_files(media.clone());
        let vault_dir = data_dir.join(VAULT_DIR);
        messenger.enable_vault(
            vault.clone(),
            Box::new(move || crate::vault::free_space(&vault_dir)),
        );
        // Only stored contacts can ring this computer.
        let known = store.clone();
        let (calls, call_events) = Calls::start(node.clone(), move |k| {
            known.contact(k).ok().flatten().is_some()
        });
        let fetch: Arc<dyn Fetch> = match HttpFetch::new() {
            Ok(f) => Arc::new(f),
            Err(e) => Arc::new(NoFetch(e)),
        };
        let pusher = HttpSender::new()
            .and_then(|sender| Pusher::load(&store, Arc::new(sender)))
            .ok()
            .map(Arc::new);
        Ok((
            Running {
                node,
                store,
                messenger,
                pusher,
                media,
                staging,
                vault,
                vault_staged,
                live: Default::default(),
                calls,
                fetch: std::sync::Mutex::new(fetch),
                previews: Previews::default(),
                gif_files,
                gifs: Gifs::default(),
                gif_key: std::sync::Mutex::new(crate::extras::built_in_gif_key()),
                call_events: std::sync::Mutex::new(Some(call_events)),
            },
            rx,
        ))
    }

    /// The chat on this computer's screen, so its notifications can be skipped.
    pub fn viewing(&self) -> Option<Key> {
        self.viewers.of(ViewerId::Desktop)
    }

    /// A screen now shows `contact` (or nothing). Showing a chat reads it.
    pub fn set_viewer(&self, viewer: ViewerId, contact: Option<Key>) {
        self.viewers.set(viewer, contact);
        if let Some(c) = contact {
            self.mark_read(&c);
        }
    }

    /// Clears a chat's unread count everywhere.
    pub fn mark_read(&self, contact: &Key) {
        let Ok(r) = self.running() else { return };
        let had = r
            .store
            .unread_counts()
            .unwrap_or_default()
            .iter()
            .any(|(k, _)| k == contact);
        if had && r.store.clear_unread(contact).is_ok() {
            self.publish(UiEventView::Unread {
                contact: hex::encode(contact),
                count: 0,
            });
        }
    }

    /// A message arrived: counts it as unread unless a screen shows that chat.
    /// True if it counted (nobody was looking).
    pub fn on_arrived(&self, contact: &Key) -> bool {
        let Ok(r) = self.running() else { return false };
        let Ok(Some(count)) = unread::on_arrived(&r.store, &self.viewers, contact) else {
            return false;
        };
        self.publish(UiEventView::Unread {
            contact: hex::encode(contact),
            count,
        });
        true
    }

    /// Unread messages across all chats.
    pub fn unread_total(&self) -> u32 {
        self.running()
            .ok()
            .and_then(|r| r.store.unread_counts().ok())
            .map_or(0, |c| c.iter().map(|(_, n)| n).sum())
    }

    /// Sends an event to every screen.
    pub fn publish(&self, ev: UiEventView) {
        let _ = self.events.send(ev);
    }

    pub fn subscribe(&self) -> broadcast::Receiver<UiEventView> {
        self.events.subscribe()
    }

    pub fn running(&self) -> Result<&Running, String> {
        self.running.as_ref().ok_or_else(|| {
            self.startup_error
                .clone()
                .unwrap_or_else(|| "YaKluu isn't running.".into())
        })
    }

    /// Closes sessions and the network endpoint so the partner sees us go offline.
    pub async fn shutdown(&self) {
        if let Some(r) = &self.running {
            // The call loop may not run again before exit: keep the line here.
            if let Some((peer, outcome)) = r.calls.shutdown().await {
                crate::calls::save_line(self, peer, outcome);
            }
            r.messenger.shutdown().await;
        }
    }

    pub fn first_run(&self) -> bool {
        !self.data_dir.join(FIRST_RUN_MARKER).exists()
    }

    pub fn dismiss_first_run(&self) -> Result<(), String> {
        std::fs::write(self.data_dir.join(FIRST_RUN_MARKER), b"1").map_err(|e| e.to_string())
    }
}

/// Who to count something unread from: a new message, or new files in the vault.
pub fn arrival(ev: &UiEvent) -> Option<Key> {
    match ev {
        UiEvent::Arrived { contact, .. } => Some(*contact),
        UiEvent::Vault { contact, added } if *added > 0 => Some(*contact),
        _ => None,
    }
}

// ---- Views ---------------------------------------------------------------

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MeView {
    pub key: String,
    pub code: String,
    pub name: String,
    pub avatar_b64: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ContactView {
    pub key: String,
    pub code: String,
    pub name: String,
    pub avatar_b64: Option<String>,
    pub state: ConnState,
    pub safety_number: String,
    pub kept: usize,
    pub unread: u32,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct ReactionView {
    pub emoji: String,
    pub mine: bool,
    /// In a group, whose it is, if not mine.
    pub who: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MessageView {
    pub id: String,
    pub contact: String,
    pub from_me: bool,
    pub ts: i64,
    pub body: String,
    pub reply_to: Option<String>,
    pub edited: bool,
    pub pinned: bool,
    pub status: MessageStatus,
    pub reactions: Vec<ReactionView>,
    pub attachments: Vec<AttachmentView>,
    pub preview: Option<PreviewView>,
    /// The pictures behind the `:name:`s in the text and the reactions.
    pub emojis: Vec<EmojiRefView>,
    /// In a group, who wrote it, if not me.
    pub from: Option<String>,
    /// In a group, who hasn't got this message of mine yet.
    pub waiting_for: Vec<String>,
    /// It's a game: how it began (JSON, made by the page).
    pub game: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEventView {
    Message {
        message: Box<MessageView>,
    },
    Arrived {
        contact: String,
        id: String,
    },
    MessageRemoved {
        contact: String,
        id: String,
    },
    Contact {
        contact: ContactView,
    },
    Connection {
        contact: String,
        state: ConnState,
    },
    Unread {
        contact: String,
        count: u32,
    },
    /// The list of paired phones (or which are online) changed.
    Devices,
    /// Someone's custom emoji changed, or a picture arrived.
    /// `picture`: only this one arrived, the lists are as they were.
    Emojis {
        picture: Option<String>,
    },
    /// A group is new, or changed.
    Group {
        group: crate::groups::GroupView,
    },
    /// A group was taken off my list.
    GroupGone {
        id: String,
    },
    /// The vault changed: the page reloads its list.
    Vault,
    Disk {
        disk: crate::disk::DiskView,
    },
    /// Someone made a move, me included (here or on my phone).
    Move {
        game: String,
        #[serde(rename = "move")]
        mv: crate::games::MoveView,
    },
    /// A note in a fast game.
    Play {
        game: String,
        from: String,
        data: String,
    },
    /// A vault file on its way, in either direction.
    VaultProgress {
        id: String,
        done: u64,
        total: u64,
    },
    /// An attachment on its way, in either direction.
    Progress {
        contact: String,
        msg: String,
        att: String,
        done: u64,
        total: u64,
    },
    /// The call changed (ringing, answered, muted, ...).
    Call {
        call: crate::calls::CallViewDto,
    },
    /// A call left a line in a chat.
    CallLine {
        line: crate::calls::CallLineView,
    },
    /// How a call ended, so the call bar can say why ("No answer", ...).
    CallEnded {
        contact: String,
        outcome: &'static str,
    },
    /// The peer lost video frames: send a keyframe of this kind.
    VideoKeyframe {
        kind: yakluu_call::video::VideoKind,
    },
}

pub fn b64(bytes: &Option<Vec<u8>>) -> Option<String> {
    bytes.as_ref().map(|b| B64.encode(b))
}

pub fn short_code(key: &Key) -> String {
    let code = ContactCode { key: *key }.encode();
    code.chars().take(14).collect()
}

pub fn display_name(c: &Contact) -> String {
    c.nickname
        .clone()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| c.name.clone())
        .unwrap_or_else(|| short_code(&c.key))
}

pub fn message_view(store: &Store, m: &Message) -> MessageView {
    let theirs = m.others.iter().map(|(emoji, who)| ReactionView {
        emoji: emoji.clone(),
        mine: false,
        who: Some(hex::encode(who)),
    });
    let unsure = m.from_me && m.status != MessageStatus::Delivered;
    let in_group = unsure && store.group(&m.contact).ok().flatten().is_some();
    let waiting = in_group.then(|| store.waiting_for(&m.id).unwrap_or_default());
    MessageView {
        id: hex::encode(m.id),
        contact: hex::encode(m.contact),
        from_me: m.from_me,
        ts: m.ts,
        body: m.body.clone(),
        reply_to: m.reply_to.map(hex::encode),
        edited: m.edited,
        pinned: m.pinned,
        status: m.status,
        reactions: m
            .reactions
            .iter()
            .map(|(emoji, mine)| ReactionView {
                emoji: emoji.clone(),
                mine: *mine,
                who: None,
            })
            .chain(theirs)
            .collect(),
        attachments: m
            .attachments
            .iter()
            .map(|a| attachment_view(store, a, m.from_me))
            .collect(),
        preview: m.preview.as_ref().map(PreviewView::in_message),
        emojis: m.emojis.iter().map(EmojiRefView::from).collect(),
        from: m.from.map(hex::encode),
        waiting_for: waiting.iter().flatten().map(hex::encode).collect(),
        game: store.game_start(m).ok().flatten(),
    }
}

impl Running {
    /// The call events, once (for the shell's loop or a test).
    pub fn take_call_events(&self) -> Option<UnboundedReceiver<CallEvent>> {
        self.call_events.lock().ok()?.take()
    }

    /// The web fetcher.
    pub fn fetcher(&self) -> Arc<dyn Fetch> {
        self.fetch.lock().unwrap().clone()
    }

    /// The GIF service key, if this version has one.
    pub fn gif_key(&self) -> Option<String> {
        self.gif_key.lock().unwrap().clone()
    }

    /// Swaps the GIF key (tests).
    pub fn set_gif_key(&self, key: Option<String>) {
        *self.gif_key.lock().unwrap() = key;
    }

    /// Swaps the web fetcher (tests use a fake web).
    pub fn set_fetch(&self, f: Arc<dyn Fetch>) {
        *self.fetch.lock().unwrap() = f;
    }

    pub fn message_view(&self, m: &Message) -> MessageView {
        message_view(&self.store, m)
    }

    pub fn me(&self) -> Result<MeView, String> {
        let p = self.store.my_profile().map_err(|e| e.to_string())?;
        Ok(MeView {
            key: hex::encode(self.node.public_key()),
            code: self.node.my_code().encode(),
            name: p.name,
            avatar_b64: b64(&p.avatar),
        })
    }

    pub fn contact_view(&self, c: &Contact) -> ContactView {
        ContactView {
            key: hex::encode(c.key),
            code: ContactCode { key: c.key }.encode(),
            name: display_name(c),
            avatar_b64: b64(&c.avatar),
            state: self.messenger.state(&c.key),
            safety_number: safety_number(&self.node.public_key(), &c.key),
            kept: self.store.count_unpinned(&c.key).unwrap_or(0),
            unread: self.unread(&c.key),
        }
    }

    pub fn unread(&self, chat: &Key) -> u32 {
        let counts = self.store.unread_counts().unwrap_or_default();
        let mine = counts.into_iter().find(|(k, _)| k == chat);
        mine.map_or(0, |(_, n)| n)
    }

    pub fn event_view(&self, ev: &UiEvent) -> Option<UiEventView> {
        Some(match ev {
            UiEvent::Message(m) => UiEventView::Message {
                message: Box::new(self.message_view(m)),
            },
            UiEvent::Arrived { contact, id } => UiEventView::Arrived {
                contact: hex::encode(contact),
                id: hex::encode(id),
            },
            UiEvent::MessageRemoved { contact, id } => UiEventView::MessageRemoved {
                contact: hex::encode(contact),
                id: hex::encode(id),
            },
            UiEvent::Contact(c) => UiEventView::Contact {
                contact: self.contact_view(c),
            },
            UiEvent::Connection { contact, state } => UiEventView::Connection {
                contact: hex::encode(contact),
                state: *state,
            },
            UiEvent::Emojis { picture, .. } => UiEventView::Emojis {
                picture: picture.map(hex::encode),
            },
            UiEvent::Group { id } => {
                // News of one I deleted doesn't put it back on the list.
                let g = self.store.group(id).ok()?.filter(|g| !g.hidden)?;
                UiEventView::Group {
                    group: self.group_view(&g),
                }
            }
            UiEvent::Move { game, mv, .. } => UiEventView::Move {
                game: hex::encode(game),
                mv: crate::games::move_view(&self.store, mv),
            },
            UiEvent::Play { from, game, data } => UiEventView::Play {
                game: hex::encode(game),
                from: hex::encode(from),
                data: data.clone(),
            },
            UiEvent::Vault { .. } => UiEventView::Vault,
            UiEvent::Disk => UiEventView::Disk {
                disk: crate::disk::disk_view(self),
            },
            UiEvent::VaultProgress {
                item, done, total, ..
            } => UiEventView::VaultProgress {
                id: hex::encode(item),
                done: *done,
                total: *total,
            },
            UiEvent::Progress {
                contact,
                msg,
                att,
                done,
                total,
            } => UiEventView::Progress {
                contact: hex::encode(contact),
                msg: hex::encode(msg),
                att: hex::encode(att),
                done: *done,
                total: *total,
            },
        })
    }
}
