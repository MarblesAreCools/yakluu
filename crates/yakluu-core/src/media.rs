//! Attachment files, encrypted at rest.
//!
//! A file is a 16-byte random salt, then the content in `CHUNK`-sized pieces,
//! each sealed with XChaCha20-Poly1305 under a key for that file
//! (BLAKE3-keyed by the media key, over salt ‖ attachment id). The nonce is the
//! attachment id, the chunk index and a flag on the last chunk, so chunks can't
//! be reordered or the end cut off unnoticed. Pieces let a reader decrypt only
//! the part it needs (video seeking) and a download resume by appending.
//!
//! Files being written are `<id>.part` and become `<id>` once their size and
//! BLAKE3 hash check out.

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};

use crate::model::{AttId, MAX_FILE};

/// Plaintext bytes per sealed piece.
pub const CHUNK: usize = 64 * 1024;
const TAG: usize = 16;
const SALT: usize = 16;
const SEALED: u64 = (CHUNK + TAG) as u64;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("File error: {0}")]
    Io(String),
    #[error("The file is too large.")]
    TooLarge,
    #[error("The file didn't arrive intact.")]
    Mismatch,
    #[error("The file isn't here.")]
    NotFound,
    #[error("The file is damaged.")]
    Damaged,
}

impl From<std::io::Error> for MediaError {
    fn from(e: std::io::Error) -> Self {
        if e.kind() == std::io::ErrorKind::NotFound {
            MediaError::NotFound
        } else {
            MediaError::Io(e.to_string())
        }
    }
}

pub struct MediaStore {
    dir: PathBuf,
    key: [u8; 32],
    limit: u64,
    /// Held by a sweep while it decides and deletes, and by whoever adds a file
    /// before the message that keeps it exists (see `hold`).
    gate: Mutex<()>,
}

impl MediaStore {
    /// `db_key` is the database key; the media key is derived from it.
    pub fn open(dir: &Path, db_key: &[u8; 32]) -> std::io::Result<MediaStore> {
        fs::create_dir_all(dir)?;
        Ok(MediaStore {
            dir: dir.to_path_buf(),
            key: blake3::derive_key("yakluu media v1", db_key),
            limit: MAX_FILE,
            gate: Mutex::new(()),
        })
    }

    /// A smaller size limit, for tests.
    pub fn with_limit(mut self, limit: u64) -> MediaStore {
        self.limit = limit;
        self
    }

    fn done_path(&self, id: &AttId) -> PathBuf {
        self.dir.join(hex::encode(id))
    }

    fn part_path(&self, id: &AttId) -> PathBuf {
        self.dir.join(format!("{}.part", hex::encode(id)))
    }

    fn cipher(&self, salt: &[u8], id: &AttId) -> XChaCha20Poly1305 {
        let mut h = blake3::Hasher::new_keyed(&self.key);
        h.update(salt);
        h.update(id);
        XChaCha20Poly1305::new(h.finalize().as_bytes().into())
    }

    /// Stores what `src` yields as a complete file. Returns its size and BLAKE3 hash.
    pub fn import(&self, id: &AttId, src: &mut impl Read) -> Result<(u64, [u8; 32]), MediaError> {
        self.remove(id);
        let mut w = self.writer(id)?;
        let mut hasher = blake3::Hasher::new();
        let mut size = 0u64;
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = src.read(&mut buf)?;
            if n == 0 {
                break;
            }
            size += n as u64;
            hasher.update(&buf[..n]);
            if let Err(e) = w.write(&buf[..n]) {
                drop(w);
                self.remove(id);
                return Err(e);
            }
        }
        let hash = *hasher.finalize().as_bytes();
        w.finish(size, hash)?;
        Ok((size, hash))
    }

    /// Writes a file, continuing a partial one at its last whole piece.
    pub fn writer(&self, id: &AttId) -> Result<MediaWriter<'_>, MediaError> {
        // Not while a sweep is deciding: it read the attachment list before this
        // file's row may have existed.
        let _gate = self.hold();
        let path = self.part_path(id);
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)?;
        let len = file.metadata()?.len();
        let salt = if len < SALT as u64 {
            let salt: [u8; SALT] = rand::random();
            file.set_len(0)?;
            file.write_all(&salt)?;
            salt
        } else {
            let mut salt = [0u8; SALT];
            file.seek(SeekFrom::Start(0))?;
            file.read_exact(&mut salt)?;
            salt
        };
        // A piece cut short by a crash is dropped.
        let whole = (len.max(SALT as u64) - SALT as u64) / SEALED;
        file.set_len(SALT as u64 + whole * SEALED)?;
        file.seek(SeekFrom::End(0))?;
        Ok(MediaWriter {
            store: self,
            id: *id,
            cipher: self.cipher(&salt, id),
            file,
            index: whole,
            buf: Vec::with_capacity(CHUNK),
        })
    }

    /// Bytes of an unfinished file kept so far (0 if none).
    pub fn stored(&self, id: &AttId) -> u64 {
        fs::metadata(self.part_path(id))
            .map(|m| (m.len().max(SALT as u64) - SALT as u64) / SEALED * CHUNK as u64)
            .unwrap_or(0)
    }

    /// The size of a complete file.
    pub fn len(&self, id: &AttId) -> Option<u64> {
        let n = fs::metadata(self.done_path(id)).ok()?.len();
        plain_len(n)
    }

    /// Bytes `start..end` (clamped to the file) of a complete file.
    pub fn read(&self, id: &AttId, start: u64, end: u64) -> Result<Vec<u8>, MediaError> {
        let mut file = File::open(self.done_path(id))?;
        let total = plain_len(file.metadata()?.len()).ok_or(MediaError::Damaged)?;
        let chunks = chunk_count(file.metadata()?.len());
        let end = end.min(total);
        if start >= end {
            return Ok(Vec::new());
        }
        let mut salt = [0u8; SALT];
        file.read_exact(&mut salt)?;
        let cipher = self.cipher(&salt, id);
        let first = start / CHUNK as u64;
        let last = (end - 1) / CHUNK as u64;
        let mut out = Vec::with_capacity((end - start) as usize);
        let mut sealed = vec![0u8; CHUNK + TAG];
        for i in first..=last {
            file.seek(SeekFrom::Start(SALT as u64 + i * SEALED))?;
            let n = read_up_to(&mut file, &mut sealed)?;
            let plain = cipher
                .decrypt(&nonce(id, i, i + 1 == chunks), &sealed[..n])
                .map_err(|_| MediaError::Damaged)?;
            let base = i * CHUNK as u64;
            let s = (start.max(base) - base) as usize;
            let e = ((end - base) as usize).min(plain.len());
            out.extend_from_slice(&plain[s..e]);
        }
        Ok(out)
    }

    /// Moves a complete file here from `from`, which must use the same key
    /// (a staging folder opened with the same database key).
    pub fn adopt(&self, from: &MediaStore, id: &AttId) -> Result<(), MediaError> {
        if from.len(id).is_none() {
            return Err(MediaError::NotFound);
        }
        fs::rename(from.done_path(id), self.done_path(id))?;
        Ok(())
    }

    /// While the guard lives no sweep runs: hold it from adding a file until the
    /// message that keeps it is saved.
    pub fn hold(&self) -> MutexGuard<'_, ()> {
        self.gate.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Deletes a file, complete or not.
    pub fn remove(&self, id: &AttId) {
        let _ = fs::remove_file(self.done_path(id));
        let _ = fs::remove_file(self.part_path(id));
    }

    /// Asks `keep` which attachments to keep, then deletes every other file.
    /// Waits for anyone holding files (see `hold`), so `keep` sees their messages.
    pub fn sweep_with(&self, keep: impl FnOnce() -> Option<HashSet<AttId>>) {
        let _gate = self.hold();
        if let Some(keep) = keep() {
            self.remove_all_but(&keep);
        }
    }

    /// Deletes every file whose attachment isn't in `keep`.
    pub fn sweep(&self, keep: &HashSet<AttId>) {
        self.sweep_with(|| Some(keep.clone()));
    }

    fn remove_all_but(&self, keep: &HashSet<AttId>) {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name();
            let Some(name) = name.to_str() else { continue };
            let stem = name.strip_suffix(".part").unwrap_or(name);
            let Ok(id) = hex::decode(stem).map(<[u8; 16]>::try_from) else {
                continue;
            };
            if let Ok(id) = id {
                if !keep.contains(&id) {
                    let _ = fs::remove_file(e.path());
                }
            }
        }
    }
}

pub struct MediaWriter<'a> {
    store: &'a MediaStore,
    id: AttId,
    cipher: XChaCha20Poly1305,
    file: File,
    index: u64,
    buf: Vec<u8>,
}

impl MediaWriter<'_> {
    /// Where this writer continues: bytes already stored.
    pub fn offset(&self) -> u64 {
        self.index * CHUNK as u64 + self.buf.len() as u64
    }

    pub fn write(&mut self, mut data: &[u8]) -> Result<(), MediaError> {
        if self.offset() + data.len() as u64 > self.store.limit {
            return Err(MediaError::TooLarge);
        }
        while !data.is_empty() {
            let take = (CHUNK - self.buf.len()).min(data.len());
            self.buf.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buf.len() == CHUNK {
                self.seal(false)?;
            }
        }
        Ok(())
    }

    fn seal(&mut self, last: bool) -> Result<(), MediaError> {
        let sealed = self
            .cipher
            .encrypt(&nonce(&self.id, self.index, last), self.buf.as_slice())
            .map_err(|_| MediaError::Io("encryption failed".into()))?;
        self.file.write_all(&sealed)?;
        self.index += 1;
        self.buf.clear();
        Ok(())
    }

    /// Seals the end, then checks the whole file against the expected size and
    /// hash. On a mismatch the file is deleted.
    pub fn finish(mut self, size: u64, hash: [u8; 32]) -> Result<(), MediaError> {
        self.seal(true)?;
        self.file.sync_all()?;
        let store = self.store;
        let id = self.id;
        drop(self);
        let part = store.part_path(&id);
        let done = store.done_path(&id);
        fs::rename(&part, &done)?;
        let ok = store.len(&id) == Some(size) && store.hash(&id).ok() == Some(hash);
        if !ok {
            store.remove(&id);
            return Err(MediaError::Mismatch);
        }
        Ok(())
    }
}

impl MediaStore {
    /// BLAKE3 of a complete file's content, reading it piece by piece.
    fn hash(&self, id: &AttId) -> Result<[u8; 32], MediaError> {
        let total = self.len(id).ok_or(MediaError::NotFound)?;
        let mut h = blake3::Hasher::new();
        let mut at = 0;
        while at < total {
            let next = (at + 16 * CHUNK as u64).min(total);
            h.update(&self.read(id, at, next)?);
            at = next;
        }
        Ok(*h.finalize().as_bytes())
    }
}

fn nonce(id: &AttId, index: u64, last: bool) -> XNonce {
    let mut n = [0u8; 24];
    n[..16].copy_from_slice(id);
    n[16..23].copy_from_slice(&index.to_be_bytes()[1..]);
    n[23] = last as u8;
    n.into()
}

/// Sealed pieces in a complete file of `file_len` bytes.
fn chunk_count(file_len: u64) -> u64 {
    (file_len.saturating_sub(SALT as u64)).div_ceil(SEALED)
}

/// Content bytes in a complete file of `file_len` bytes (None if impossible).
fn plain_len(file_len: u64) -> Option<u64> {
    let body = file_len.checked_sub(SALT as u64)?;
    let full = body / SEALED;
    let rest = body % SEALED;
    if rest == 0 {
        // The last piece is always shorter than a whole one: this file was cut.
        return None;
    }
    let tail = rest.checked_sub(TAG as u64)?;
    Some(full * CHUNK as u64 + tail)
}

fn read_up_to(f: &mut File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}
