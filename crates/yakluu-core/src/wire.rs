//! Frames on the chat stream: a big-endian u32 length, then that many bytes of JSON.

use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize};

use crate::emoji::{EmojiHash, EmojiRef};
use crate::live::{LiveFile, LiveId, LiveOffer};
use crate::model::{b64, Event, MsgId};
use crate::vault::{VaultId, VaultItem};

/// Version 2 knows group events; version 1 would confirm them and throw them away.
pub const PROTOCOL_VERSION: u32 = 3;
pub(crate) const GROUPS_SINCE: u32 = 2;
pub(crate) const GAMES_SINCE: u32 = 3;
/// Largest frame we accept. A 300 KB avatar is about 400 KB as base64.
pub const MAX_FRAME: usize = 1 << 20;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // Frames are short-lived; boxing buys nothing.
pub enum Frame {
    Hello {
        version: u32,
    },
    Event(Event),
    Ack {
        id: [u8; 16],
    },
    Done,
    /// My whole custom emoji list: at the start of a session and after each change.
    Emojis {
        list: Vec<EmojiRef>,
    },
    /// Asks for the picture of an emoji on the other side's list.
    WantEmoji {
        hash: EmojiHash,
    },
    /// The answer: no picture if it isn't on the list any more.
    EmojiImage {
        hash: EmojiHash,
        #[serde(with = "b64", default)]
        data: Option<Vec<u8>>,
    },
    /// Everything I have in the vault for you, `VAULT_BATCH` at a time.
    Vault {
        items: Vec<VaultItem>,
        more: bool,
    },
    /// Which of your vault items are here in full.
    VaultHave {
        ids: Vec<VaultId>,
    },
    /// The live folders I share with you, all of them.
    Live {
        offers: Vec<LiveOffer>,
    },
    /// What I have in one we share, `LIVE_BATCH` at a time.
    LiveFiles {
        id: LiveId,
        files: Vec<LiveFile>,
        more: bool,
    },
    /// Whether something of yours waits because my disk is full.
    Disk {
        full: bool,
    },
    /// A note in a fast game: never kept, and lost if it can't go out now.
    Play {
        game: MsgId,
        data: String,
    },
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum WireError {
    #[error("frame too large")]
    TooLarge,
    #[error("malformed frame")]
    Malformed,
    #[error("connection closed")]
    Closed,
    /// An event this version doesn't understand. It is acked and skipped.
    #[error("unknown event")]
    UnknownEvent([u8; 16]),
    /// A frame type this version doesn't understand. It is skipped.
    #[error("unknown frame")]
    UnknownFrame,
}

/// Just enough of an event to ack it.
#[derive(Deserialize)]
struct EventId {
    id: [u8; 16],
}

#[derive(Deserialize)]
enum AnyFrame {
    Event(EventId),
}

pub fn encode(frame: &Frame) -> Result<Vec<u8>, WireError> {
    let json = serde_json::to_vec(frame).map_err(|_| WireError::Malformed)?;
    if json.len() > MAX_FRAME {
        return Err(WireError::TooLarge);
    }
    let mut out = Vec::with_capacity(4 + json.len());
    out.extend_from_slice(&(json.len() as u32).to_be_bytes());
    out.extend_from_slice(&json);
    Ok(out)
}

pub async fn write_frame(send: &mut SendStream, frame: &Frame) -> Result<(), WireError> {
    let bytes = encode(frame)?;
    send.write_all(&bytes).await.map_err(|_| WireError::Closed)
}

/// Reads one frame. A length over `MAX_FRAME` fails before any of the body is read.
pub async fn read_frame(recv: &mut RecvStream) -> Result<Frame, WireError> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len)
        .await
        .map_err(|_| WireError::Closed)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(WireError::TooLarge);
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf)
        .await
        .map_err(|_| WireError::Closed)?;
    decode(&buf)
}

/// Parses a frame body. Valid JSON from a newer version is reported as
/// unknown, so it can be skipped instead of dropping the connection.
pub fn decode(buf: &[u8]) -> Result<Frame, WireError> {
    if let Ok(f) = serde_json::from_slice::<Frame>(buf) {
        return Ok(f);
    }
    if let Ok(AnyFrame::Event(e)) = serde_json::from_slice::<AnyFrame>(buf) {
        return Err(WireError::UnknownEvent(e.id));
    }
    match serde_json::from_slice::<serde_json::Value>(buf) {
        Ok(serde_json::Value::Object(o)) if o.len() == 1 => Err(WireError::UnknownFrame),
        _ => Err(WireError::Malformed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::EventBody;

    #[test]
    fn max_avatar_profile_fits_in_a_frame() {
        let ev = Event {
            id: [1; 16],
            ts: 0,
            body: EventBody::Profile {
                name: "x".repeat(32),
                avatar: Some(vec![0xff; 300 * 1024]),
            },
        };
        assert!(encode(&Frame::Event(ev)).is_ok());
    }

    #[test]
    fn biggest_vault_frames_fit() {
        use crate::vault::{valid_items, MAX_VAULT_ITEMS, VAULT_BATCH};
        let item = |n: usize| VaultItem {
            id: (u128::MAX - n as u128).to_be_bytes(),
            folder: "'".repeat(200),
            name: "é".repeat(127),
            size: u64::from(u32::MAX) / 2,
            hash: [255; 32],
            ts: i64::MIN,
            note: "𝔞".repeat(500),
            live: Some([255; 16]),
        };
        let items: Vec<_> = (0..VAULT_BATCH).map(item).collect();
        assert!(valid_items(&items));
        assert!(encode(&Frame::Vault { items, more: true }).is_ok());
        let ids = vec![[255; 16]; MAX_VAULT_ITEMS];
        assert!(encode(&Frame::VaultHave { ids }).is_ok());
    }

    #[test]
    fn biggest_live_folder_lists_fit() {
        use crate::live::{valid_path, LIVE_BATCH, MAX_LIVE};
        let path = format!("{}/{}", "'".repeat(190), "é".repeat(127));
        assert!(valid_path("Map", &path));
        let file = LiveFile {
            path,
            hash: Some([255; 32]),
            edits: [u64::MAX; 2],
            item: Some([255; 16]),
        };
        let files = Frame::LiveFiles {
            id: [255; 16],
            files: vec![file; LIVE_BATCH],
            more: true,
        };
        assert!(encode(&files).is_ok());
        let offer = LiveOffer {
            id: [255; 16],
            name: "𝔞".repeat(50),
            can_edit: true,
        };
        let offers = vec![offer; MAX_LIVE];
        assert!(encode(&Frame::Live { offers }).is_ok());
    }

    #[test]
    fn biggest_emoji_picture_and_list_fit_in_a_frame() {
        use crate::emoji::{MAX_EMOJIS, MAX_EMOJI_IMAGE, MAX_EMOJI_NAME};
        let image = Frame::EmojiImage {
            hash: [255; 32],
            data: Some(vec![0xff; MAX_EMOJI_IMAGE]),
        };
        assert!(encode(&image).is_ok());
        let list = vec![
            EmojiRef {
                name: "x".repeat(MAX_EMOJI_NAME),
                hash: [255; 32]
            };
            MAX_EMOJIS
        ];
        assert!(encode(&Frame::Emojis { list }).is_ok());
    }

    #[test]
    fn decode_tells_unknown_from_broken() {
        let ev =
            br#"{"Event":{"id":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1],"ts":0,"body":{"Sticker":{}}}}"#;
        assert_eq!(decode(ev), Err(WireError::UnknownEvent([1; 16])));
        assert_eq!(
            decode(br#"{"Typing":{"on":true}}"#),
            Err(WireError::UnknownFrame)
        );
        assert_eq!(decode(b"{not json"), Err(WireError::Malformed));
        assert_eq!(decode(b"[1,2]"), Err(WireError::Malformed));
    }

    #[test]
    fn hello_round_trips() {
        let bytes = encode(&Frame::Hello { version: 1 }).unwrap();
        let f: Frame = serde_json::from_slice(&bytes[4..]).unwrap();
        assert_eq!(f, Frame::Hello { version: 1 });
    }
}
