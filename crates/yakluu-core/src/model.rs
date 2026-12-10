//! Data types shared by the store, sync protocol and UI.

use serde::{Deserialize, Serialize};

pub type Key = [u8; 32];
/// 6 bytes big-endian milliseconds, then 10 random bytes: sorts by time.
pub type MsgId = [u8; 16];

pub fn new_id(now_ms: i64) -> [u8; 16] {
    let mut id: [u8; 16] = rand::random();
    id[..6].copy_from_slice(&now_ms.to_be_bytes()[2..8]);
    id
}

/// Serializes optional bytes as base64 so avatars stay small on the wire and on disk.
pub mod b64 {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(v: &Option<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(b) => s.serialize_some(&STANDARD.encode(b)),
            None => s.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
        Option::<String>::deserialize(d)?
            .map(|t| STANDARD.decode(t).map_err(serde::de::Error::custom))
            .transpose()
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub key: Key,
    pub nickname: Option<String>,
    pub name: Option<String>,
    #[serde(with = "b64", default)]
    pub avatar: Option<Vec<u8>>,
    pub added_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MessageStatus {
    Sending,
    Waiting,
    Delivered,
    Received,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub id: MsgId,
    pub contact: Key,
    pub from_me: bool,
    pub ts: i64,
    pub body: String,
    pub reply_to: Option<MsgId>,
    pub edited: bool,
    pub deleted: bool,
    pub pinned: bool,
    pub pin_ts: i64,
    pub grace_until: Option<i64>,
    pub status: MessageStatus,
    /// (emoji, reacted by me)
    pub reactions: Vec<(String, bool)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Profile {
    pub name: String,
    #[serde(with = "b64", default)]
    pub avatar: Option<Vec<u8>>,
}

/// What the author of a pinned message wrote, so a peer that trimmed it can restore it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// True if the event's sender wrote the message.
    pub from_sender: bool,
    pub ts: i64,
    pub body: String,
    pub reply_to: Option<MsgId>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum EventBody {
    Msg {
        id: MsgId,
        body: String,
        reply_to: Option<MsgId>,
    },
    Edit {
        id: MsgId,
        body: String,
    },
    Delete {
        id: MsgId,
    },
    React {
        id: MsgId,
        emoji: String,
        on: bool,
    },
    Pin {
        id: MsgId,
        pinned: bool,
        snapshot: Option<Snapshot>,
    },
    Profile {
        name: String,
        #[serde(with = "b64", default)]
        avatar: Option<Vec<u8>>,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: [u8; 16],
    pub ts: i64,
    pub body: EventBody,
}

/// A phone paired with this computer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub key: Key,
    pub name: String,
    pub added_at: i64,
    /// Its Web Push subscription (JSON), once it turned notifications on.
    pub push: Option<String>,
}
