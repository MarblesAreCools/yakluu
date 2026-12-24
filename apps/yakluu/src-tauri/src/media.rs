//! Attachments on this computer: staging files before they're sent, showing
//! them (the `yakluu-media` scheme), reading them for phones, and saving copies.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::Serialize;
use yakluu_core::media::{MediaError, MediaStore, CHUNK};
use yakluu_core::{
    clean_file_name, own, AttId, AttState, Attachment, Key, Message, MsgId, Store, MAX_ATTACHMENTS,
    MAX_FILE, MAX_THUMB,
};

/// Shown inline; anything else is a file card and is served as plain bytes.
pub const INLINE_IMAGE: &[&str] = &["image/png", "image/jpeg", "image/gif", "image/webp"];
pub const INLINE_VIDEO: &[&str] = &["video/mp4", "video/webm", "video/quicktime"];
/// Most bytes one `media_read` returns (a phone frame must hold it as base64).
pub const MAX_READ: u64 = 512 * 1024;
/// Most bytes one upload piece may carry.
pub const MAX_PIECE: usize = 512 * 1024;
/// Most bytes one ranged scheme response carries; the player asks again for more.
pub const MAX_RANGE: u64 = 4 * 1024 * 1024;
/// Files waiting in the composer (all chats together).
const MAX_STAGED: usize = 3 * MAX_ATTACHMENTS;
/// A staged file or upload untouched this long was abandoned (a phone that
/// went away mid-upload, a chat closed mid-paste): its room and disk are freed.
pub const STALE: Duration = Duration::from_secs(2 * 3600);
/// Thumbnails are made only for pictures up to this size.
const MAX_THUMB_SOURCE: u64 = 50 * 1024 * 1024;
const OCTET: &str = "application/octet-stream";

pub fn kind(mime: &str) -> &'static str {
    if INLINE_IMAGE.contains(&mime) {
        "image"
    } else if INLINE_VIDEO.contains(&mime) {
        "video"
    } else {
        "file"
    }
}

/// The type of a file judged from its first bytes, never from its name.
pub fn sniff(head: &[u8]) -> String {
    infer::get(head)
        .map(|t| t.mime_type().to_string())
        .unwrap_or_else(|| OCTET.into())
}

fn mb(n: u64) -> u64 {
    n / (1024 * 1024)
}

fn too_big(name: &str) -> String {
    format!("“{name}” is bigger than {} MB.", mb(MAX_FILE))
}

const TOO_MANY: &str = "Too many files are waiting to be sent. Send or remove some first.";
const GONE: &str = "That file is no longer waiting to be sent. Add it again.";
const NOT_HERE: &str = "That file isn't on this computer (yet).";

/// A file waiting in the composer.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Staged {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub kind: String,
}

/// An attachment as the screens see it. The thumbnail is fetched separately.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct AttachmentView {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub kind: String,
    pub state: AttState,
    pub has_thumb: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub duration_ms: Option<u32>,
}

pub fn attachment_view(store: &Store, a: &Attachment, from_me: bool) -> AttachmentView {
    let fallback = if from_me {
        AttState::Local
    } else {
        AttState::Fetching
    };
    AttachmentView {
        id: hex::encode(a.id),
        name: a.name.clone(),
        mime: a.mime.clone(),
        size: a.size,
        kind: kind(&a.mime).into(),
        state: store.att_state(&a.id).ok().flatten().unwrap_or(fallback),
        has_thumb: a.thumb.is_some(),
        width: a.width,
        height: a.height,
        duration_ms: a.duration_ms,
    }
}

/// A file in a chat's list of files.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FileView {
    #[serde(flatten)]
    pub file: AttachmentView,
    pub msg: String,
    pub ts: i64,
    pub from_me: bool,
    /// In a group, who sent it, if not me.
    pub from: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FilePage {
    pub files: Vec<FileView>,
    /// Ask with this for the ones before these.
    pub next: Option<String>,
}

fn staged_view(a: &Attachment) -> Staged {
    Staged {
        id: hex::encode(a.id),
        name: a.name.clone(),
        mime: a.mime.clone(),
        size: a.size,
        kind: kind(&a.mime).into(),
    }
}

pub fn att_from_hex(s: &str) -> Result<AttId, String> {
    hex::decode(s)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| GONE.to_string())
}

struct Upload {
    name: String,
    size: u64,
    written: u64,
    hasher: blake3::Hasher,
    hash: Option<[u8; 32]>,
}

/// Files picked for sending, kept encrypted in their own folder until sent
/// (the main media folder deletes files no message points to).
pub struct Staging {
    pub files: MediaStore,
    /// My key, which marks the files' ids as mine.
    me: Key,
    items: Mutex<HashMap<AttId, Attachment>>,
    uploads: Mutex<HashMap<AttId, Upload>>,
    /// When each staged file or upload was last added to.
    touched: Mutex<HashMap<AttId, Instant>>,
}

impl Staging {
    /// Opens the staging folder, clearing anything left from a previous run.
    pub fn open(dir: &Path, db_key: &[u8; 32], me: Key) -> std::io::Result<Staging> {
        let files = MediaStore::open(dir, db_key)?;
        files.sweep(&HashSet::new());
        Ok(Staging {
            files,
            me,
            items: Mutex::new(HashMap::new()),
            uploads: Mutex::new(HashMap::new()),
            touched: Mutex::new(HashMap::new()),
        })
    }

    fn new_id(&self) -> AttId {
        own(rand::random(), &self.me)
    }

    fn touch(&self, id: &AttId) {
        self.touched.lock().unwrap().insert(*id, Instant::now());
    }

    /// Frees what was abandoned before `now - STALE`.
    pub fn prune_at(&self, now: Instant) {
        let old: Vec<AttId> = self
            .touched
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, t)| now.saturating_duration_since(**t) > STALE)
            .map(|(id, _)| *id)
            .collect();
        for id in old {
            self.discard(&id);
        }
    }

    fn room(&self) -> Result<(), String> {
        self.prune_at(Instant::now());
        let n = self.items.lock().unwrap().len() + self.uploads.lock().unwrap().len();
        if n >= MAX_STAGED {
            return Err(TOO_MANY.into());
        }
        Ok(())
    }

    /// Stages a file from disk (picked or dropped on this computer).
    pub fn stage_path(&self, path: &Path) -> Result<Staged, String> {
        let shown = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let unreadable = || format!("Couldn't read “{}”.", clean_file_name(&shown));
        let meta = std::fs::metadata(path).map_err(|_| unreadable())?;
        if !meta.is_file() {
            return Err(unreadable());
        }
        if meta.len() > MAX_FILE {
            let big = too_big(&clean_file_name(&shown));
            return Err(format!("{big} The vault takes files up to 2 GB."));
        }
        self.room()?;
        let mime = sniff(&head_of(path).map_err(|_| unreadable())?);
        let converted = convert(path, &mime);
        let (src, name) = match &converted {
            Some((p, ext)) => (p.clone(), with_extension(&shown, ext)),
            None => (path.to_path_buf(), shown.clone()),
        };
        let result = self.import(&src, &name);
        if let Some((p, _)) = converted {
            let _ = std::fs::remove_file(p);
        }
        result
    }

    /// Stages bytes already in memory (a GIF from the picker).
    pub fn stage_bytes(&self, name: &str, bytes: &[u8]) -> Result<Staged, String> {
        if bytes.len() as u64 > MAX_FILE {
            return Err(too_big(&clean_file_name(name)));
        }
        self.room()?;
        let id = self.new_id();
        let (size, hash) = self
            .files
            .import(&id, &mut Cursor::new(bytes))
            .map_err(|_| "Couldn't keep that file. Try again.".to_string())?;
        let mime = sniff(bytes);
        let thumb = if kind(&mime) == "image" {
            thumbnail(bytes)
        } else {
            None
        };
        Ok(self.add(id, name, mime, size, hash, thumb))
    }

    fn import(&self, src: &Path, name: &str) -> Result<Staged, String> {
        let unreadable = || format!("Couldn't read “{}”.", clean_file_name(name));
        let mime = sniff(&head_of(src).map_err(|_| unreadable())?);
        let id = self.new_id();
        let mut file = std::fs::File::open(src).map_err(|_| unreadable())?;
        let (size, hash) = self.files.import(&id, &mut file).map_err(|e| match e {
            MediaError::TooLarge => too_big(&clean_file_name(name)),
            _ => unreadable(),
        })?;
        let thumb = if kind(&mime) == "image" && size <= MAX_THUMB_SOURCE {
            std::fs::read(src).ok().and_then(|b| thumbnail(&b))
        } else {
            None
        };
        Ok(self.add(id, name, mime, size, hash, thumb))
    }

    fn add(
        &self,
        id: AttId,
        name: &str,
        mime: String,
        size: u64,
        hash: [u8; 32],
        thumb: Option<Thumb>,
    ) -> Staged {
        let att = Attachment {
            id,
            name: clean_file_name(name),
            mime,
            size,
            hash,
            width: thumb.as_ref().map(|t| t.width),
            height: thumb.as_ref().map(|t| t.height),
            thumb: thumb.map(|t| t.jpeg),
            duration_ms: None,
        };
        let view = staged_view(&att);
        self.items.lock().unwrap().insert(id, att);
        self.touch(&id);
        view
    }

    /// Starts receiving a file in pieces (from a phone, or pasted in the window).
    pub fn upload_begin(&self, name: &str, size: u64) -> Result<String, String> {
        if size > MAX_FILE {
            return Err(too_big(&clean_file_name(name)));
        }
        self.room()?;
        let id = self.new_id();
        self.uploads.lock().unwrap().insert(
            id,
            Upload {
                name: name.to_string(),
                size,
                written: 0,
                hasher: blake3::Hasher::new(),
                hash: None,
            },
        );
        self.touch(&id);
        Ok(hex::encode(id))
    }

    /// The next piece, in order. Every piece but the last is a whole number of
    /// 64 KiB blocks, so the encrypted file can be reopened between pieces.
    pub fn upload_chunk(&self, id: &AttId, offset: u64, data: &[u8]) -> Result<(), String> {
        let mut uploads = self.uploads.lock().unwrap();
        let up = uploads.get_mut(id).ok_or(GONE)?;
        let end = offset + data.len() as u64;
        let bad = || "The file didn't arrive in one piece. Try adding it again.".to_string();
        if up.hash.is_some() || offset != up.written || end > up.size || data.len() > MAX_PIECE {
            return Err(bad());
        }
        let last = end == up.size;
        if !last && (data.is_empty() || !data.len().is_multiple_of(CHUNK)) {
            return Err(bad());
        }
        let mut w = self.files.writer(id).map_err(|e| e.to_string())?;
        if w.offset() != offset {
            return Err(bad());
        }
        w.write(data).map_err(|e| e.to_string())?;
        up.hasher.update(data);
        up.written = end;
        self.touch(id);
        if last {
            let hash = *up.hasher.finalize().as_bytes();
            w.finish(up.size, hash).map_err(|e| e.to_string())?;
            up.hash = Some(hash);
        }
        Ok(())
    }

    /// The whole file arrived: it now waits in the composer like a picked one.
    pub fn upload_finish(&self, id: &AttId) -> Result<Staged, String> {
        let mut up = self.uploads.lock().unwrap().remove(id).ok_or(GONE)?;
        if up.hash.is_none() && up.size == 0 {
            let hash = *up.hasher.finalize().as_bytes();
            let w = self.files.writer(id).map_err(|e| e.to_string())?;
            w.finish(0, hash).map_err(|e| e.to_string())?;
            up.hash = Some(hash);
        }
        let Some(hash) = up.hash else {
            self.files.remove(id);
            return Err("The file didn't arrive completely. Try adding it again.".into());
        };
        let head = self.files.read(id, 0, 8192).map_err(|e| e.to_string())?;
        let mime = sniff(&head);
        let thumb = if kind(&mime) == "image" && up.size <= MAX_THUMB_SOURCE {
            self.files
                .read(id, 0, up.size)
                .ok()
                .and_then(|b| thumbnail(&b))
        } else {
            None
        };
        Ok(self.add(*id, &up.name, mime, up.size, hash, thumb))
    }

    /// A video's poster frame and size, grabbed by the screen that staged it.
    pub fn set_poster(
        &self,
        id: &AttId,
        thumb: Vec<u8>,
        width: u32,
        height: u32,
        duration_ms: Option<u32>,
    ) -> Result<(), String> {
        let mut items = self.items.lock().unwrap();
        let att = items.get_mut(id).ok_or(GONE)?;
        if kind(&att.mime) != "video" {
            return Err("Only videos take a poster frame.".into());
        }
        if thumb.len() > MAX_THUMB
            || !matches!(
                sniff(&thumb).as_str(),
                "image/jpeg" | "image/webp" | "image/png"
            )
        {
            return Err("That poster frame isn't a small picture.".into());
        }
        att.thumb = Some(thumb);
        att.width = Some(width);
        att.height = Some(height);
        att.duration_ms = duration_ms;
        Ok(())
    }

    /// Removes a file from the composer (or abandons an upload).
    pub fn discard(&self, id: &AttId) {
        self.items.lock().unwrap().remove(id);
        self.uploads.lock().unwrap().remove(id);
        self.touched.lock().unwrap().remove(id);
        self.files.remove(id);
    }

    /// The staged attachments for `ids`, in order, without removing them.
    pub fn get(&self, ids: &[AttId]) -> Result<Vec<Attachment>, String> {
        if ids.len() > MAX_ATTACHMENTS {
            return Err(format!(
                "You can send at most {MAX_ATTACHMENTS} files at once."
            ));
        }
        let unique: HashSet<_> = ids.iter().collect();
        if unique.len() != ids.len() {
            return Err(GONE.into());
        }
        let items = self.items.lock().unwrap();
        ids.iter()
            .map(|id| items.get(id).cloned().ok_or_else(|| GONE.to_string()))
            .collect()
    }

    /// Forgets attachments that were sent (their files moved to the media folder).
    pub fn forget(&self, ids: &[AttId]) {
        let mut items = self.items.lock().unwrap();
        let mut touched = self.touched.lock().unwrap();
        for id in ids {
            items.remove(id);
            touched.remove(id);
        }
    }
}

fn head_of(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut head = Vec::with_capacity(8192);
    std::fs::File::open(path)?
        .take(8192)
        .read_to_end(&mut head)?;
    Ok(head)
}

fn with_extension(name: &str, ext: &str) -> String {
    let stem = Path::new(name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    format!("{stem}.{ext}")
}

/// macOS: HEIC photos become JPEG and QuickTime videos H.264 MP4, with the
/// system's own tools, so the other computer can show them. None if nothing
/// was converted (then the original is sent).
#[cfg(target_os = "macos")]
fn convert(path: &Path, mime: &str) -> Option<(PathBuf, &'static str)> {
    use std::process::{Command, Stdio};
    let (ext, cmd) = match mime {
        "image/heif" | "image/heic" => ("jpg", "/usr/bin/sips"),
        "video/quicktime" => ("mp4", "/usr/bin/avconvert"),
        _ => return None,
    };
    let out = std::env::temp_dir().join(format!(
        "yakluu-{}.{ext}",
        hex::encode(rand::random::<[u8; 8]>())
    ));
    let mut c = Command::new(cmd);
    if ext == "jpg" {
        c.args(["-s", "format", "jpeg"])
            .arg(path)
            .arg("--out")
            .arg(&out);
    } else {
        c.args(["--preset", "PresetHighestQuality", "--source"])
            .arg(path)
            .arg("--output")
            .arg(&out);
    }
    let ok = c
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    if ok && size > 0 && size <= MAX_FILE {
        Some((out, ext))
    } else {
        let _ = std::fs::remove_file(&out);
        None
    }
}

#[cfg(not(target_os = "macos"))]
fn convert(_path: &Path, _mime: &str) -> Option<(PathBuf, &'static str)> {
    None
}

pub struct Thumb {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// A JPEG of at most `MAX_THUMB` bytes and 320 px on the long side, turned the
/// way the camera meant, plus the picture's own (turned) size.
pub fn thumbnail(bytes: &[u8]) -> Option<Thumb> {
    use image::codecs::jpeg::JpegEncoder;
    use image::{DynamicImage, ImageDecoder, ImageReader, Limits};
    let mut limits = Limits::default();
    limits.max_image_width = Some(16_384);
    limits.max_image_height = Some(16_384);
    limits.max_alloc = Some(512 * 1024 * 1024);
    let mut reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.limits(limits);
    let mut decoder = reader.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    for side in [320, 240, 160, 96] {
        let small = img.thumbnail(side, side).to_rgb8();
        for quality in [80, 60, 40] {
            let mut jpeg = Vec::new();
            JpegEncoder::new_with_quality(&mut jpeg, quality)
                .encode_image(&small)
                .ok()?;
            if jpeg.len() <= MAX_THUMB {
                return Some(Thumb {
                    jpeg,
                    width: img.width(),
                    height: img.height(),
                });
            }
        }
    }
    None
}

// ---- Reading attachments ------------------------------------------------------

/// The message and attachment for ids from a screen.
pub fn find(store: &Store, msg: &MsgId, att: &AttId) -> Result<(Message, Attachment), String> {
    let m = store
        .message(msg)
        .ok()
        .flatten()
        .ok_or("That message no longer exists.")?;
    let a = m
        .attachments
        .iter()
        .find(|a| a.id == *att)
        .cloned()
        .ok_or(NOT_HERE)?;
    Ok((m, a))
}

/// True if the whole file is here and checked.
fn present(media: &MediaStore, store: &Store, a: &Attachment) -> bool {
    matches!(
        store.att_state(&a.id).ok().flatten(),
        Some(AttState::Local | AttState::Done)
    ) && media.len(&a.id) == Some(a.size)
}

/// Up to `MAX_READ` bytes of an attachment (or its thumbnail) from `offset`.
pub fn read(
    media: &MediaStore,
    store: &Store,
    msg: &MsgId,
    att: &AttId,
    offset: u64,
    len: u64,
    thumb: bool,
) -> Result<Vec<u8>, String> {
    let (_, a) = find(store, msg, att)?;
    let len = len.min(MAX_READ);
    if thumb {
        let t = a.thumb.ok_or(NOT_HERE)?;
        let s = (offset as usize).min(t.len());
        let e = (offset.saturating_add(len) as usize).min(t.len());
        return Ok(t[s..e].to_vec());
    }
    if !present(media, store, &a) {
        return Err(NOT_HERE.into());
    }
    media
        .read(&a.id, offset, offset.saturating_add(len))
        .map_err(|_| NOT_HERE.to_string())
}

/// Writes a complete attachment to `to`, piece by piece.
pub fn save_to(
    media: &MediaStore,
    store: &Store,
    msg: &MsgId,
    att: &AttId,
    to: &Path,
) -> Result<(), String> {
    let (_, a) = find(store, msg, att)?;
    if !present(media, store, &a) {
        return Err(NOT_HERE.into());
    }
    let failed = |_| "Couldn't save the file there. Try another folder.".to_string();
    let mut out = std::fs::File::create(to).map_err(failed)?;
    let mut at = 0;
    while at < a.size {
        let next = (at + 16 * CHUNK as u64).min(a.size);
        let piece = media
            .read(&a.id, at, next)
            .map_err(|_| NOT_HERE.to_string())?;
        out.write_all(&piece).map_err(failed)?;
        at = next;
    }
    out.sync_all().map_err(failed)?;
    Ok(())
}

/// The app's own page, on each system (and the dev server in debug builds).
const APP_ORIGINS: &[&str] = &[
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
    #[cfg(debug_assertions)]
    "http://localhost:1421",
];

/// The origin to allow for a CORS read (so the page can grab a video frame):
/// only the app's own page, never anything else.
pub fn cors_origin(origin: Option<&str>) -> Option<&str> {
    origin.filter(|o| APP_ORIGINS.contains(o))
}

/// A response from the `yakluu-media` scheme: status, headers, body.
pub type Reply = (u16, Vec<(&'static str, String)>, Vec<u8>);

pub(crate) fn not_found() -> Reply {
    (404, vec![("Cache-Control", "no-store".into())], Vec::new())
}

/// Serves `/<message id>/<attachment id>` (the thumbnail with `thumb`), with
/// byte ranges so videos can seek. Only types that are safe to show inline get
/// their own type; everything else is served as plain bytes, never sniffed.
pub fn respond(
    media: &MediaStore,
    store: &Store,
    path: &str,
    thumb: bool,
    range: Option<&str>,
) -> Reply {
    let mut parts = path.trim_matches('/').split('/');
    let (Some(m), Some(a), None) = (parts.next(), parts.next(), parts.next()) else {
        return not_found();
    };
    let ids = (
        hex::decode(m).ok().and_then(|b| MsgId::try_from(b).ok()),
        hex::decode(a).ok().and_then(|b| AttId::try_from(b).ok()),
    );
    let (Some(msg), Some(att)) = ids else {
        return not_found();
    };
    let Ok((_, a)) = find(store, &msg, &att) else {
        return not_found();
    };
    let mut headers = vec![
        ("X-Content-Type-Options", "nosniff".to_string()),
        ("Cache-Control", "no-store".to_string()),
    ];
    if thumb {
        let Some(t) = a.thumb else {
            return not_found();
        };
        let mime = sniff(&t);
        if !matches!(mime.as_str(), "image/jpeg" | "image/png" | "image/webp") {
            return not_found();
        }
        headers.push(("Content-Type", mime));
        return (200, headers, t);
    }
    if !present(media, store, &a) {
        return not_found();
    }
    serve(media, &a, headers, range)
}

/// Serves `/staged/<id>`: a file waiting in the composer, so the window can
/// preview it and grab a video's poster frame. Gone once sent or removed.
pub fn respond_staged(staging: &Staging, path: &str, range: Option<&str>) -> Reply {
    let Some(id) = path
        .trim_matches('/')
        .strip_prefix("staged/")
        .and_then(|h| hex::decode(h).ok())
        .and_then(|b| AttId::try_from(b).ok())
    else {
        return not_found();
    };
    let Some(a) = staging.items.lock().unwrap().get(&id).cloned() else {
        return not_found();
    };
    let headers = vec![
        ("X-Content-Type-Options", "nosniff".to_string()),
        ("Cache-Control", "no-store".to_string()),
    ];
    serve(&staging.files, &a, headers, range)
}

/// A whole file (200) or the asked-for part of it (206), typed only if it is
/// safe to show inline.
pub(crate) fn serve(
    files: &MediaStore,
    a: &Attachment,
    mut headers: Vec<(&'static str, String)>,
    range: Option<&str>,
) -> Reply {
    let media = files;
    let mime = if kind(&a.mime) == "file" {
        OCTET.to_string()
    } else {
        a.mime.clone()
    };
    headers.push(("Content-Type", mime));
    headers.push(("Accept-Ranges", "bytes".into()));
    let total = a.size;
    let Some((start, end)) = range.and_then(|r| parse_range(r, total)) else {
        if range.is_some_and(|r| r.trim().starts_with("bytes=")) {
            headers.push(("Content-Range", format!("bytes */{total}")));
            return (416, headers, Vec::new());
        }
        return match media.read(&a.id, 0, total) {
            Ok(body) => (200, headers, body),
            Err(_) => not_found(),
        };
    };
    let end = end.min(start + MAX_RANGE);
    match media.read(&a.id, start, end) {
        Ok(body) => {
            headers.push((
                "Content-Range",
                format!("bytes {start}-{}/{total}", end - 1),
            ));
            (206, headers, body)
        }
        Err(_) => not_found(),
    }
}

/// `bytes=a-b`, `bytes=a-` or `bytes=-n` as a half-open range inside the file;
/// None if it can't be satisfied (or isn't one simple range).
fn parse_range(header: &str, total: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    if spec.contains(',') {
        return None;
    }
    let (a, b) = spec.split_once('-')?;
    let (start, end) = match (a.trim(), b.trim()) {
        ("", n) => {
            let n: u64 = n.parse().ok()?;
            (total.saturating_sub(n), total)
        }
        (s, "") => (s.parse().ok()?, total),
        (s, e) => (
            s.parse().ok()?,
            e.parse::<u64>().ok()?.saturating_add(1).min(total),
        ),
    };
    (start < end && start < total).then_some((start, end))
}

pub fn b64(bytes: &[u8]) -> String {
    B64.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{add_contact_impl, send_impl};
    use crate::core::AppCore;
    use std::time::{Duration, Instant};
    use yakluu_net::{ContactCode, MemoryStore, NetMode};

    fn png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbImage::from_fn(w, h, |x, y| {
            image::Rgb([
                (x * 7 % 256) as u8,
                (y * 13 % 256) as u8,
                ((x ^ y) % 256) as u8,
            ])
        });
        let mut out = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    async fn core_with_contact(dir: &Path) -> (AppCore, String) {
        let (core, _rx) = AppCore::start(
            dir,
            &MemoryStore::default(),
            &MemoryStore::default(),
            NetMode::LocalOnlyForTests,
        )
        .await;
        assert_eq!(core.startup_error, None);
        let other = yakluu_net::Node::start(rand::random(), NetMode::LocalOnlyForTests)
            .await
            .unwrap();
        let code = ContactCode {
            key: other.public_key(),
        }
        .encode();
        let key = add_contact_impl(&core, &code, None).unwrap().contact.key;
        (core, key)
    }

    #[test]
    fn sniff_ignores_extension() {
        let dir = tempfile::tempdir().unwrap();
        let staging = Staging::open(&dir.path().join("staging"), &[1; 32], [2; 32]).unwrap();
        let p = dir.path().join("notes.txt");
        std::fs::write(&p, png(40, 30)).unwrap();
        let s = staging.stage_path(&p).unwrap();
        assert_eq!((s.mime.as_str(), s.kind.as_str()), ("image/png", "image"));
        assert_eq!(s.name, "notes.txt");
        let p = dir.path().join("cat.png");
        std::fs::write(&p, b"<!doctype html><script>alert(1)</script>").unwrap();
        let s = staging.stage_path(&p).unwrap();
        assert_eq!(s.kind, "file");
        assert_ne!(s.mime, "image/png");
        let p = dir.path().join("pic.svg");
        std::fs::write(&p, b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        assert_eq!(staging.stage_path(&p).unwrap().kind, "file");
    }

    #[test]
    fn stale_uploads_and_staged_files_expire() {
        let dir = tempfile::tempdir().unwrap();
        let staging = Staging::open(&dir.path().join("staging"), &[1; 32], [2; 32]).unwrap();
        // An upload abandoned halfway (the phone went away), and a picked file left waiting.
        let up = att_from_hex(&staging.upload_begin("v.mov", 3 * CHUNK as u64).unwrap()).unwrap();
        staging.upload_chunk(&up, 0, &vec![1; CHUNK]).unwrap();
        let p = dir.path().join("a.bin");
        std::fs::write(&p, b"abc").unwrap();
        let left = att_from_hex(&staging.stage_path(&p).unwrap().id).unwrap();
        assert!(staging.files.stored(&up) > 0);
        // Not yet: still there an hour later.
        staging.prune_at(Instant::now() + Duration::from_secs(3600));
        assert!(staging.get(&[left]).is_ok());
        // Hours later both are gone, files included, and their room is free again.
        staging.prune_at(Instant::now() + STALE + Duration::from_secs(1));
        assert!(staging.get(&[left]).is_err());
        assert!(staging
            .upload_chunk(&up, CHUNK as u64, &vec![1; CHUNK])
            .is_err());
        assert_eq!(staging.files.stored(&up), 0);
        assert_eq!(staging.files.len(&left), None);
        for _ in 0..MAX_STAGED {
            staging.upload_begin("x", 1).unwrap();
        }
    }

    #[test]
    fn only_the_app_page_may_read_media_with_cors() {
        for ok in [
            "tauri://localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
        ] {
            assert_eq!(cors_origin(Some(ok)), Some(ok), "{ok}");
        }
        for no in ["https://evil.example", "http://localhost:1421x", "null", ""] {
            assert_eq!(cors_origin(Some(no)), None, "{no}");
        }
        assert_eq!(cors_origin(None), None);
    }

    #[test]
    fn thumbnail_fits_limits() {
        let t = thumbnail(&png(2000, 1000)).unwrap();
        assert!(t.jpeg.len() <= MAX_THUMB, "{} bytes", t.jpeg.len());
        assert_eq!((t.width, t.height), (2000, 1000));
        let small = image::load_from_memory(&t.jpeg).unwrap();
        assert!(small.width() <= 320 && small.height() <= 320);
        assert_eq!(sniff(&t.jpeg), "image/jpeg");
        // Noise compresses badly: still under the limit.
        let noise: Vec<u8> = (0..1200 * 1200 * 3)
            .map(|i: u32| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
            .collect();
        let img = image::RgbImage::from_raw(1200, 1200, noise).unwrap();
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        assert!(thumbnail(&bytes).unwrap().jpeg.len() <= MAX_THUMB);
        assert!(thumbnail(b"not a picture").is_none());
    }

    #[test]
    fn upload_chunks_must_be_in_order_and_capped() {
        let dir = tempfile::tempdir().unwrap();
        let staging = Staging::open(&dir.path().join("staging"), &[1; 32], [2; 32]).unwrap();
        let data: Vec<u8> = (0..(2 * CHUNK + 1000)).map(|i| (i % 253) as u8).collect();
        let id = att_from_hex(&staging.upload_begin("a.bin", data.len() as u64).unwrap()).unwrap();
        // Out of order, not a whole block, too large, past the end: refused.
        assert!(staging
            .upload_chunk(&id, CHUNK as u64, &data[CHUNK..2 * CHUNK])
            .is_err());
        assert!(staging.upload_chunk(&id, 0, &data[..1000]).is_err());
        assert!(staging
            .upload_chunk(&id, 0, &vec![0; MAX_PIECE + CHUNK])
            .is_err());
        // Finishing early fails and forgets the upload.
        staging.upload_chunk(&id, 0, &data[..CHUNK]).unwrap();
        let id2 = att_from_hex(&staging.upload_begin("b.bin", data.len() as u64).unwrap()).unwrap();
        assert!(staging.upload_finish(&id2).is_err());
        assert!(staging.upload_chunk(&id2, 0, &data[..CHUNK]).is_err());
        // In order: accepted, and the file reads back whole.
        staging
            .upload_chunk(&id, CHUNK as u64, &data[CHUNK..2 * CHUNK])
            .unwrap();
        assert!(staging
            .upload_chunk(
                &id,
                2 * CHUNK as u64,
                &[data[2 * CHUNK..].to_vec(), vec![1]].concat()
            )
            .is_err());
        staging
            .upload_chunk(&id, 2 * CHUNK as u64, &data[2 * CHUNK..])
            .unwrap();
        let s = staging.upload_finish(&id).unwrap();
        assert_eq!((s.size, s.kind.as_str()), (data.len() as u64, "file"));
        assert_eq!(staging.files.read(&id, 0, u64::MAX).unwrap(), data);
        let got = &staging.get(&[id]).unwrap()[0];
        assert_eq!(got.hash, *blake3::hash(&data).as_bytes());
        // Too big from the start; an empty file works.
        assert!(staging.upload_begin("huge", MAX_FILE + 1).is_err());
        let e = att_from_hex(&staging.upload_begin("empty", 0).unwrap()).unwrap();
        assert_eq!(staging.upload_finish(&e).unwrap().size, 0);
        // A picture upload gets a thumbnail.
        let pic = png(64, 48);
        let p = att_from_hex(&staging.upload_begin("p.png", pic.len() as u64).unwrap()).unwrap();
        staging.upload_chunk(&p, 0, &pic).unwrap();
        assert_eq!(staging.upload_finish(&p).unwrap().kind, "image");
        let a = &staging.get(&[p]).unwrap()[0];
        assert!(a.thumb.is_some());
        assert_eq!((a.width, a.height), (Some(64), Some(48)));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn files_are_found_by_name_words_and_kind() {
        use crate::commands::files_impl;
        let dir = tempfile::tempdir().unwrap();
        let (core, contact) = core_with_contact(dir.path()).await;
        let r = core.running().unwrap();
        let send = |name: &str, bytes: &[u8], body: &str| {
            let p = dir.path().join(name);
            std::fs::write(&p, bytes).unwrap();
            let s = r.staging.stage_path(&p).unwrap();
            send_impl(&core, &contact, body, None, vec![s.id]).unwrap()
        };
        send("Lobby Plan.pdf", b"%PDF-1.4 hello", "");
        send("IMG_1.png", &png(30, 20), "the new lobby");
        let last = send("notes.txt", b"hello", "");
        let names = |q: &str, kind: Option<&str>| {
            let page = files_impl(&core, &contact, q, kind, None).unwrap();
            assert_eq!(page.next, None);
            page.files
                .into_iter()
                .map(|f| f.file.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names("", None),
            ["notes.txt", "IMG_1.png", "Lobby Plan.pdf"]
        );
        // By name or by what was written with it, whatever the capitals.
        assert_eq!(names(" LOBBY ", None), ["IMG_1.png", "Lobby Plan.pdf"]);
        assert_eq!(names("lobby", Some("media")), ["IMG_1.png"]);
        assert_eq!(names("", Some("file")), ["notes.txt", "Lobby Plan.pdf"]);
        assert!(names("nothing", None).is_empty());

        let page = files_impl(&core, &contact, "", None, None).unwrap();
        let v = serde_json::to_value(&page.files[0]).unwrap();
        assert_eq!(v["msg"], last.id);
        assert_eq!((&v["kind"], &v["from_me"]), (&"file".into(), &true.into()));

        // Many come a page at a time, each once.
        for i in 0..70 {
            send(&format!("part {i}.txt"), b"x", "");
        }
        let first = files_impl(&core, &contact, "part", None, None).unwrap();
        let rest = files_impl(&core, &contact, "part", None, first.next).unwrap();
        assert_eq!(rest.next, None);
        let mut all: Vec<_> = first.files.iter().chain(&rest.files).collect();
        assert!(first.files.len() < 70);
        assert_eq!(all.len(), 70);
        all.sort_by_key(|f| &f.file.id);
        all.dedup_by_key(|f| &f.file.id);
        assert_eq!(all.len(), 70);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn files_of_messages_trimmed_by_sending_are_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let (core, contact) = core_with_contact(dir.path()).await;
        let r = core.running().unwrap();
        // Of all that has bytes, only GIFs are cleared with old messages.
        let a = dir.path().join("a.gif");
        std::fs::write(&a, b"GIF89a\x01\x00\x01\x00\x00\x00\x00;").unwrap();
        let sa = r.staging.stage_path(&a).unwrap();
        assert_eq!(sa.mime, "image/gif");
        let ida = att_from_hex(&sa.id).unwrap();
        send_impl(&core, &contact, "", None, vec![sa.id]).unwrap();
        assert!(r.media.len(&ida).is_some());
        // 1000 more: the GIF's message is the oldest and is dropped.
        for i in 0..1000 {
            send_impl(&core, &contact, &format!("m{i}"), None, vec![]).unwrap();
        }
        let gone = async {
            while r.media.len(&ida).is_some() {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(5), gone)
            .await
            .expect("the dropped message's file is deleted");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stage_and_send_two_files() {
        let dir = tempfile::tempdir().unwrap();
        let (core, contact) = core_with_contact(dir.path()).await;
        let r = core.running().unwrap();
        let a = dir.path().join("a.png");
        std::fs::write(&a, png(30, 20)).unwrap();
        let b = dir.path().join("b.pdf");
        std::fs::write(&b, b"%PDF-1.4 hello").unwrap();
        let sa = r.staging.stage_path(&a).unwrap();
        let sb = r.staging.stage_path(&b).unwrap();
        // Unknown staged ids are refused and nothing is sent.
        assert!(send_impl(&core, &contact, "", None, vec!["00".repeat(16)]).is_err());
        let m = send_impl(
            &core,
            &contact,
            "",
            None,
            vec![sa.id.clone(), sb.id.clone()],
        )
        .unwrap();
        assert_eq!(m.attachments.len(), 2);
        assert_eq!(m.attachments[0].kind, "image");
        assert!(m.attachments[0].has_thumb);
        assert_eq!(m.attachments[0].state, AttState::Local);
        assert_eq!(m.attachments[1].name, "b.pdf");
        // The files moved from staging to the media folder and can be read.
        let msg: MsgId = hex::decode(&m.id).unwrap().try_into().unwrap();
        let ida = att_from_hex(&sa.id).unwrap();
        let idb = att_from_hex(&sb.id).unwrap();
        assert_eq!(r.staging.files.len(&ida), None);
        assert_eq!(
            read(&r.media, &r.store, &msg, &idb, 0, 100, false).unwrap(),
            b"%PDF-1.4 hello"
        );
        assert!(!read(&r.media, &r.store, &msg, &ida, 0, 100, true)
            .unwrap()
            .is_empty());
        // Sent ids are no longer staged.
        assert!(send_impl(&core, &contact, "again", None, vec![sa.id]).is_err());
        let out = dir.path().join("saved.pdf");
        save_to(&r.media, &r.store, &msg, &idb, &out).unwrap();
        assert_eq!(std::fs::read(out).unwrap(), b"%PDF-1.4 hello");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn media_scheme_serves_ranges() {
        let dir = tempfile::tempdir().unwrap();
        let (core, contact) = core_with_contact(dir.path()).await;
        let r = core.running().unwrap();
        // A staged file is served for previews until it's sent.
        let pic = dir.path().join("p.png");
        std::fs::write(&pic, png(8, 8)).unwrap();
        let sp0 = r.staging.stage_path(&pic).unwrap();
        let staged_path = format!("/staged/{}", sp0.id);
        let (st, h, body) = respond_staged(&r.staging, &staged_path, None);
        assert_eq!((st, body), (200, png(8, 8)));
        assert!(h.contains(&("Content-Type", "image/png".to_string())));
        assert_eq!(respond_staged(&r.staging, "/staged/zz", None).0, 404);
        send_impl(&core, &contact, "", None, vec![sp0.id.clone()]).unwrap();
        assert_eq!(respond_staged(&r.staging, &staged_path, None).0, 404);
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 249) as u8).collect();
        let mut wrap = b"\x00\x00\x00\x18ftypmp42".to_vec();
        wrap.extend_from_slice(&data);
        let v = dir.path().join("v.mp4");
        std::fs::write(&v, &wrap).unwrap();
        let svg = dir.path().join("x.svg");
        std::fs::write(&svg, b"<svg xmlns='http://www.w3.org/2000/svg'/>").unwrap();
        let sv = r.staging.stage_path(&v).unwrap();
        assert_eq!(sv.mime, "video/mp4");
        let ss = r.staging.stage_path(&svg).unwrap();
        let pdf = dir.path().join("x.pdf");
        std::fs::write(&pdf, b"%PDF-1.4 hello").unwrap();
        let sp = r.staging.stage_path(&pdf).unwrap();
        assert_eq!(sp.mime, "application/pdf");
        let m = send_impl(
            &core,
            &contact,
            "",
            None,
            vec![sv.id.clone(), ss.id.clone(), sp.id.clone()],
        )
        .unwrap();
        let path = format!("/{}/{}", m.id, sv.id);
        let header =
            |h: &[(&str, String)], k: &str| h.iter().find(|(n, _)| *n == k).map(|(_, v)| v.clone());
        let (st, h, body) = respond(&r.media, &r.store, &path, false, Some("bytes=0-99"));
        assert_eq!((st, body.as_slice()), (206, &wrap[..100]));
        assert_eq!(
            header(&h, "Content-Range").unwrap(),
            format!("bytes 0-99/{}", wrap.len())
        );
        assert_eq!(header(&h, "Content-Type").unwrap(), "video/mp4");
        assert_eq!(header(&h, "X-Content-Type-Options").unwrap(), "nosniff");
        let (st, _, body) = respond(&r.media, &r.store, &path, false, Some("bytes=100-"));
        assert_eq!((st, body.as_slice()), (206, &wrap[100..]));
        let (st, _, body) = respond(&r.media, &r.store, &path, false, Some("bytes=-10"));
        assert_eq!((st, body.as_slice()), (206, &wrap[wrap.len() - 10..]));
        let past = format!("bytes={}-", wrap.len());
        let (st, h, _) = respond(&r.media, &r.store, &path, false, Some(&past));
        assert_eq!(st, 416);
        assert_eq!(
            header(&h, "Content-Range").unwrap(),
            format!("bytes */{}", wrap.len())
        );
        let (st, _, body) = respond(&r.media, &r.store, &path, false, None);
        assert_eq!((st, body), (200, wrap.clone()));
        // Unknown ids, wrong pairings and junk paths are 404.
        let other = format!("/{}/{}", "00".repeat(16), sv.id);
        assert_eq!(respond(&r.media, &r.store, &other, false, None).0, 404);
        assert_eq!(
            respond(&r.media, &r.store, "/../../etc/passwd", false, None).0,
            404
        );
        assert_eq!(respond(&r.media, &r.store, &path, true, None).0, 404);
        // SVG is never served as a picture, and other files only as plain bytes.
        for id in [&ss.id, &sp.id] {
            let p = format!("/{}/{}", m.id, id);
            let (st, h, _) = respond(&r.media, &r.store, &p, false, None);
            assert_eq!(st, 200);
            assert_eq!(header(&h, "Content-Type").unwrap(), OCTET);
        }
    }
}
