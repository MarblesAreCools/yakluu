//! Data types shared by the store, sync protocol and UI.

use serde::{Deserialize, Serialize};

use crate::emoji::{EmojiHash, EmojiRef};

pub type Key = [u8; 32];
/// 6 bytes big-endian milliseconds, then 10 random bytes: sorts by time. Ours end in a
/// mark of who made them (see `own`).
pub type MsgId = [u8; 16];

pub fn new_id(now_ms: i64) -> [u8; 16] {
    let mut id: [u8; 16] = rand::random();
    id[..6].copy_from_slice(&now_ms.to_be_bytes()[2..8]);
    id
}

/// `id` with its last 5 bytes replaced by a mark of who made it, so nobody else can
/// use it for something of theirs.
pub fn own(mut id: [u8; 16], author: &Key) -> [u8; 16] {
    let mut h = blake3::Hasher::new();
    h.update(b"yakluu id 1\n").update(author).update(&id[..11]);
    id[11..].copy_from_slice(&h.finalize().as_bytes()[..5]);
    id
}

/// Whether `author` made `id`.
pub fn is_own(id: &[u8; 16], author: &Key) -> bool {
    own(*id, author) == *id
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

pub type AttId = [u8; 16];

/// Files per message, bytes per file, bytes per thumbnail, characters per file name.
pub const MAX_ATTACHMENTS: usize = 10;
pub const MAX_FILE: u64 = 100 * 1024 * 1024;
pub const MAX_THUMB: usize = 32 * 1024;

/// Where a saved GIF came from.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum GifKind {
    /// Starred from search or from the chat.
    Favorite,
    /// Added from a file on this computer.
    Upload,
}

impl GifKind {
    pub fn as_str(self) -> &'static str {
        match self {
            GifKind::Favorite => "favorite",
            GifKind::Upload => "upload",
        }
    }
}

/// A GIF kept on this computer for the picker (its bytes are in the GIF media folder).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct SavedGif {
    pub id: AttId,
    pub kind: GifKind,
    pub name: String,
    pub size: u64,
    pub hash: [u8; 32],
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// When it was saved (ms).
    pub added: i64,
}

/// Most bytes in a link preview's address.
pub const MAX_PREVIEW_URL: usize = 2048;
/// Most characters in a link preview's title, description and site name.
pub const MAX_PREVIEW_TITLE: usize = 300;
pub const MAX_PREVIEW_DESC: usize = 1000;
pub const MAX_PREVIEW_SITE: usize = 100;

/// The card under a message with a link, made by the sender's computer (the
/// receiver never opens the link).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct LinkPreview {
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub site: String,
    /// A small JPEG, PNG or WebP (at most `MAX_THUMB` bytes).
    #[serde(with = "b64", default)]
    pub image: Option<Vec<u8>>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

/// True for the picture formats a preview may carry.
pub fn is_preview_image(b: &[u8]) -> bool {
    b.starts_with(&[0xFF, 0xD8, 0xFF])
        || b.starts_with(&[0x89, b'P', b'N', b'G'])
        || (b.len() >= 12 && &b[..4] == b"RIFF" && &b[8..12] == b"WEBP")
}

fn web_url(url: &str) -> bool {
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && url.len() <= MAX_PREVIEW_URL
        && !url.chars().any(|c| c.is_control() || c.is_whitespace())
}

impl LinkPreview {
    /// True if it keeps within every limit.
    pub fn valid(&self) -> bool {
        web_url(&self.url)
            && self.title.chars().count() <= MAX_PREVIEW_TITLE
            && self.description.chars().count() <= MAX_PREVIEW_DESC
            && self.site.chars().count() <= MAX_PREVIEW_SITE
            && self
                .image
                .as_ref()
                .is_none_or(|i| i.len() <= MAX_THUMB && is_preview_image(i))
    }

    /// Cut down to the limits (for one of mine), or `None` if the address is unusable.
    pub fn trimmed(self) -> Option<LinkPreview> {
        if !web_url(&self.url) {
            return None;
        }
        let cut = |s: String, n: usize| s.chars().take(n).collect::<String>();
        let image = self
            .image
            .filter(|i| i.len() <= MAX_THUMB && is_preview_image(i));
        Some(LinkPreview {
            title: cut(self.title, MAX_PREVIEW_TITLE),
            description: cut(self.description, MAX_PREVIEW_DESC),
            site: cut(self.site, MAX_PREVIEW_SITE),
            width: image.as_ref().and(self.width),
            height: image.as_ref().and(self.height),
            image,
            url: self.url,
        })
    }
}
pub const MAX_FILE_NAME: usize = 200;

/// A file sent with a message. The bytes travel separately (`yakluu/files/1`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub id: AttId,
    /// For showing only; never used as a path.
    pub name: String,
    /// Sniffed from the content by the sender.
    pub mime: String,
    pub size: u64,
    /// BLAKE3 of the whole file.
    pub hash: [u8; 32],
    #[serde(with = "b64", default)]
    pub thumb: Option<Vec<u8>>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub duration_ms: Option<u32>,
}

impl Attachment {
    /// A photo, video or file someone may want back. GIFs are only for fun: they
    /// go with old messages.
    pub fn is_file(&self) -> bool {
        self.mime != "image/gif"
    }
}

/// Where a file's bytes are: mine (`Local`), on the way, here, or given up on.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AttState {
    Local,
    Fetching,
    Done,
    Failed,
}

impl AttState {
    pub fn as_str(self) -> &'static str {
        match self {
            AttState::Local => "local",
            AttState::Fetching => "fetching",
            AttState::Done => "done",
            AttState::Failed => "failed",
        }
    }

    pub fn parse(s: &str) -> Option<AttState> {
        Some(match s {
            "local" => AttState::Local,
            "fetching" => AttState::Fetching,
            "done" => AttState::Done,
            "failed" => AttState::Failed,
            _ => return None,
        })
    }
}

/// Characters that make a name read differently from what it is (`exe.png` tricks).
pub(crate) fn hides_text(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// A file name safe to show: no path separators or control characters, at most
/// `MAX_FILE_NAME` characters, never empty.
pub fn clean_file_name(name: &str) -> String {
    let n: String = name
        .chars()
        .filter(|c| !c.is_control() && !hides_text(*c))
        .map(|c| if c == '/' || c == '\\' { '_' } else { c })
        .collect();
    let n: String = n.trim().chars().take(MAX_FILE_NAME).collect();
    if n.is_empty() {
        "file".into()
    } else {
        n
    }
}

/// The sidebar's text for a message: its caption, or what it carries.
pub fn preview(m: &Message) -> String {
    if !m.body.trim().is_empty() || m.attachments.is_empty() {
        return m.body.clone();
    }
    let first = &m.attachments[0];
    let what = if first.mime.starts_with("image/") {
        "📷 Photo".to_string()
    } else if first.mime.starts_with("video/") {
        "🎬 Video".to_string()
    } else {
        format!("📎 {}", first.name)
    };
    match m.attachments.len() {
        1 => what,
        n => format!("{what} +{}", n - 1),
    }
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
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub preview: Option<LinkPreview>,
    /// The custom emoji behind the `:name:`s in the text and the reactions.
    #[serde(default)]
    pub emojis: Vec<EmojiRef>,
    /// In a group, who wrote it (None if I did).
    #[serde(default)]
    pub from: Option<Key>,
    /// In a group, the others' reactions; `reactions` has mine.
    #[serde(default)]
    pub others: Vec<(String, Key)>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Profile {
    pub name: String,
    #[serde(with = "b64", default)]
    pub avatar: Option<Vec<u8>>,
}

impl Message {
    /// It has a file in it, so it's never cleared to make room.
    pub fn has_files(&self) -> bool {
        self.attachments.iter().any(Attachment::is_file)
    }
}

/// What the author of a pinned message wrote, so a peer that trimmed it can restore it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// True if the event's sender wrote the message.
    pub from_sender: bool,
    pub ts: i64,
    pub body: String,
    pub reply_to: Option<MsgId>,
    #[serde(default)]
    pub attachments: Vec<Attachment>,
    #[serde(default)]
    pub preview: Option<LinkPreview>,
    #[serde(default)]
    pub emojis: Vec<EmojiRef>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum EventBody {
    Msg {
        id: MsgId,
        body: String,
        reply_to: Option<MsgId>,
        #[serde(default)]
        attachments: Vec<Attachment>,
        #[serde(default)]
        preview: Option<LinkPreview>,
        #[serde(default)]
        emojis: Vec<EmojiRef>,
    },
    Edit {
        id: MsgId,
        body: String,
        #[serde(default)]
        emojis: Vec<EmojiRef>,
    },
    Delete {
        id: MsgId,
    },
    React {
        id: MsgId,
        emoji: String,
        on: bool,
        /// The picture, when `emoji` is a custom one (`:name:`).
        #[serde(default)]
        custom: Option<EmojiHash>,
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
    /// Something done in the game on a message. The first, 0, begins it.
    Move {
        game: MsgId,
        n: u32,
        data: String,
    },
    /// Something in a group, signed by whoever did it.
    Group(crate::group::Signed),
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

/// How a call went, as the small line in a chat says it. Local to this
/// computer: never synced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CallLineKind {
    /// A call that was answered (`secs` long, at least 1).
    Call,
    /// It rang here and nobody answered.
    Missed,
    /// It rang here and we declined.
    Refused,
    /// We called; nobody answered.
    NoAnswer,
    /// We called; they declined.
    Declined,
    /// We called and hung up first.
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallLine {
    pub id: [u8; 16],
    pub contact: Key,
    /// Unix ms.
    pub ts: i64,
    pub kind: CallLineKind,
    pub secs: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_reads_as_what_it_is() {
        // Shown as "photoexe.png" otherwise.
        assert_eq!(clean_file_name("photo\u{202E}gnp.exe"), "photognp.exe");
        assert_eq!(clean_file_name("\u{200F}"), "file");
    }
}
