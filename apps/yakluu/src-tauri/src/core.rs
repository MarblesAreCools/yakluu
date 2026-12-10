//! App state: startup, the running messenger, and the shapes sent to the UI.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::Serialize;
use tokio::sync::mpsc::UnboundedReceiver;
use yakluu_core::messenger::{ConnState, Messenger, UiEvent};
use yakluu_core::{Contact, Key, Message, MessageStatus, Store, StoreError};
use yakluu_net::{safety_number, ContactCode, KeyStore, NetMode, Node, CHAT_ALPN};

pub const KEYCHAIN_SERVICE: &str = "app.yakluu.desktop";
pub const DB_FILE: &str = "yakluu.db";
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
}

pub struct AppCore {
    pub data_dir: PathBuf,
    pub running: Option<Running>,
    pub startup_error: Option<String>,
    pub warning: Option<String>,
    /// The chat on screen, so its notifications can be skipped.
    viewing: std::sync::Mutex<Option<Key>>,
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
            viewing: Default::default(),
        };
        match Self::start_inner(data_dir, db_keys, id_keys, mode).await {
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
        let store = Arc::new(store);
        let node = Node::start_with(secret, mode, vec![CHAT_ALPN.to_vec()])
            .await
            .map_err(|e| format!("Couldn't start networking: {e}"))?;
        let (messenger, rx) = Messenger::start(node.clone(), store.clone()).await;
        Ok((
            Running {
                node,
                store,
                messenger,
            },
            rx,
        ))
    }

    pub fn viewing(&self) -> Option<Key> {
        *self.viewing.lock().expect("viewing lock")
    }

    pub fn set_viewing(&self, contact: Option<Key>) {
        *self.viewing.lock().expect("viewing lock") = contact;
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

// ---- Views ---------------------------------------------------------------

#[derive(Serialize, Clone, Debug)]
pub struct MeView {
    pub code: String,
    pub name: String,
    pub avatar_b64: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct ContactView {
    pub key: String,
    pub code: String,
    pub name: String,
    pub avatar_b64: Option<String>,
    pub state: ConnState,
    pub safety_number: String,
    pub kept: usize,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct ReactionView {
    pub emoji: String,
    pub mine: bool,
}

#[derive(Serialize, Clone, Debug)]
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
}

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiEventView {
    Message { message: MessageView },
    Arrived { contact: String, id: String },
    MessageRemoved { contact: String, id: String },
    Contact { contact: ContactView },
    Connection { contact: String, state: ConnState },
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

pub fn message_view(m: &Message) -> MessageView {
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
            })
            .collect(),
    }
}

impl Running {
    pub fn me(&self) -> Result<MeView, String> {
        let p = self.store.my_profile().map_err(|e| e.to_string())?;
        Ok(MeView {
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
        }
    }

    pub fn event_view(&self, ev: &UiEvent) -> Option<UiEventView> {
        Some(match ev {
            UiEvent::Message(m) => UiEventView::Message {
                message: message_view(m),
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
        })
    }
}
