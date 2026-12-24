//! Attachment bytes between contacts, on their own protocol (`yakluu/files/1`).
//!
//! The receiver pulls: on a new stream it sends `Get { msg, att, offset }` and
//! the sender answers `Ok { size }` followed by the bytes from `offset` to the
//! end, or `NotFound`. The sender only serves a file of its own message to the
//! contact that message went to. The receiver writes as bytes arrive (so a cut
//! connection resumes from what it has) and checks size and BLAKE3 at the end.
//!
//! In a group anyone who has a file gives it to the others. Its author is asked
//! first; whoever else only while the author is off, or doesn't have it.
//!
//! Vault files travel the same way with `GetVault { item, offset }`, on a
//! connection of their own, so a big one doesn't hold up photos in the chat.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::media::{MediaError, MediaStore, CHUNK};
use crate::messenger::{UiEvent, UiTx};
use crate::model::{AttId, AttState, Key, Message, MsgId};
use crate::room::{NoRoom, DISK_SPARE};
use crate::store::Store;
use crate::vault::{VaultId, VaultState};

pub const FILES_ALPN: &[u8] = b"yakluu/files/1";
/// Requests and replies are tiny; anything bigger is refused.
const MAX_FRAME: usize = 4096;
/// Progress reaches the UI at most this often per file.
const PROGRESS_EVERY: Duration = Duration::from_millis(200);
/// How often a download checks that its message still exists.
const CHECK_EVERY: u64 = 1024 * 1024;

#[derive(Serialize, Deserialize, Debug, PartialEq, Eq)]
enum FileFrame {
    Get { msg: MsgId, att: AttId, offset: u64 },
    Ok { size: u64 },
    NotFound,
    GetVault { item: VaultId, offset: u64 },
}

#[derive(Debug, thiserror::Error)]
pub enum FileError {
    #[error("connection lost")]
    Lost,
    #[error("the peer misbehaved")]
    Bad,
}

async fn write_ff(send: &mut SendStream, f: &FileFrame) -> Result<(), FileError> {
    let json = serde_json::to_vec(f).map_err(|_| FileError::Bad)?;
    send.write_all(&(json.len() as u32).to_be_bytes())
        .await
        .map_err(|_| FileError::Lost)?;
    send.write_all(&json).await.map_err(|_| FileError::Lost)
}

async fn read_ff(recv: &mut RecvStream) -> Result<FileFrame, FileError> {
    let mut len = [0u8; 4];
    recv.read_exact(&mut len)
        .await
        .map_err(|_| FileError::Lost)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > MAX_FRAME {
        return Err(FileError::Bad);
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf)
        .await
        .map_err(|_| FileError::Lost)?;
    serde_json::from_slice(&buf).map_err(|_| FileError::Bad)
}

/// A file that can travel: a message's attachment, or something in the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Att { msg: MsgId, att: AttId },
    Vault(VaultId),
}

impl What {
    /// The name its bytes are kept under.
    fn id(&self) -> &[u8; 16] {
        match self {
            What::Att { att, .. } => att,
            What::Vault(id) => id,
        }
    }

    fn get(self, offset: u64) -> FileFrame {
        match self {
            What::Att { msg, att } => FileFrame::Get { msg, att, offset },
            What::Vault(item) => FileFrame::GetVault { item, offset },
        }
    }
}

/// Downloads run side by side per contact: one for the chat, one for the vault.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Lane {
    Chat,
    Vault,
}

/// Where vault files are kept, and how to ask for the free disk space there.
pub(crate) struct VaultFiles {
    pub media: Arc<MediaStore>,
    pub free: FreeSpace,
}

pub type FreeSpace = Box<dyn Fn() -> Option<u64> + Send + Sync>;

/// Asks for a file from `offset`. Some((size, bytes to come)) or None if the peer won't serve it.
async fn open_get(
    conn: &Connection,
    what: What,
    offset: u64,
) -> Result<Option<(u64, RecvStream)>, FileError> {
    let (mut send, mut recv) = conn.open_bi().await.map_err(|_| FileError::Lost)?;
    write_ff(&mut send, &what.get(offset)).await?;
    let _ = send.finish();
    match read_ff(&mut recv).await? {
        FileFrame::Ok { size } => Ok(Some((size, recv))),
        FileFrame::NotFound => Ok(None),
        FileFrame::Get { .. } | FileFrame::GetVault { .. } => Err(FileError::Bad),
    }
}

/// Asks for a file and reads only the answer: its size, or None if refused.
pub async fn request(conn: &Connection, what: What, offset: u64) -> Result<Option<u64>, FileError> {
    Ok(open_get(conn, what, offset).await?.map(|(size, _)| size))
}

/// File transfer state shared by the messenger's tasks.
pub struct Files {
    pub(crate) store: Arc<Store>,
    pub(crate) media: Arc<MediaStore>,
    /// Set once by `enable_vault`.
    pub(crate) vault: OnceLock<VaultFiles>,
    ui: UiTx,
    wakes: Mutex<HashMap<(Key, Lane), Arc<Notify>>>,
    /// Open download connections.
    conns: Mutex<HashMap<(Key, Lane), Connection>>,
    pace: Mutex<Option<Duration>>,
    served: Mutex<Vec<(AttId, u64)>>,
    /// Per download: tries in a row that ended early with nothing new, and
    /// mismatches so far (kept across reconnects).
    tries: Mutex<HashMap<AttId, Tries>>,
    /// Who we have a session with.
    online: Mutex<HashSet<Key>>,
    /// Downloads going on, so a file in a group comes from one person at a time.
    claimed: Mutex<HashSet<[u8; 16]>>,
    /// Who can't give us a group's file, and until when not to ask.
    refused: Mutex<HashMap<(Key, AttId), Instant>>,
}

/// Holds a download until it ends, however it does.
struct Claim<'a>(&'a Files, [u8; 16]);

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.0.claimed.lock().expect("claimed lock").remove(&self.1);
    }
}

/// Someone who doesn't have a file may get it soon.
const ASK_AGAIN: Duration = Duration::from_secs(20);
/// Someone whose copy is bad won't get a better one.
const BAD_COPY: Duration = Duration::from_secs(3600);

#[derive(Default, Clone, Copy)]
struct Tries {
    stalls: u32,
    mismatches: u32,
}

/// A download that keeps ending early without anything new is given up
/// (the sender's copy is likely damaged), so the ones after it still come.
const MAX_STALLS: u32 = 3;

struct Throttle(Option<Instant>);

impl Throttle {
    fn due(&mut self) -> bool {
        if self.0.is_some_and(|t| t.elapsed() < PROGRESS_EVERY) {
            return false;
        }
        self.0 = Some(Instant::now());
        true
    }
}

impl Files {
    pub(crate) fn new(store: Arc<Store>, media: Arc<MediaStore>, ui: UiTx) -> Files {
        Files {
            store,
            media,
            vault: OnceLock::new(),
            ui,
            wakes: Mutex::new(HashMap::new()),
            conns: Mutex::new(HashMap::new()),
            pace: Mutex::new(None),
            served: Mutex::new(Vec::new()),
            tries: Mutex::new(HashMap::new()),
            online: Mutex::new(HashSet::new()),
            claimed: Mutex::new(HashSet::new()),
            refused: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn wake_handle(&self, contact: &Key, lane: Lane) -> Arc<Notify> {
        self.wakes
            .lock()
            .expect("wakes lock")
            .entry((*contact, lane))
            .or_default()
            .clone()
    }

    /// Something to fetch from `contact` may have changed.
    pub(crate) fn wake(&self, contact: &Key) {
        self.wake_handle(contact, Lane::Chat).notify_one();
        self.wake_handle(contact, Lane::Vault).notify_one();
    }

    /// The same in a chat: with a contact, or with anyone in a group.
    pub(crate) fn wake_chat(&self, chat: &Key) {
        match self.store.group(chat).ok().flatten() {
            Some(g) => g.members.iter().for_each(|m| self.wake(&m.key)),
            None => self.wake(chat),
        }
    }

    pub(crate) fn wake_all(&self) {
        for w in self.wakes.lock().expect("wakes lock").values() {
            w.notify_one();
        }
    }

    /// Someone came or went: who to ask for a group's files may have changed.
    pub(crate) fn set_online(&self, peer: &Key, on: bool) {
        {
            let mut online = self.online.lock().expect("online lock");
            if on {
                online.insert(*peer);
            } else {
                online.remove(peer);
            }
        }
        self.wake_all();
    }

    fn refuse(&self, peer: &Key, att: &AttId, how_long: Duration) {
        let mut refused = self.refused.lock().expect("refused lock");
        refused.retain(|_, until| *until > Instant::now());
        refused.insert((*peer, *att), Instant::now() + how_long);
    }

    fn has_refused(&self, peer: &Key, att: &AttId) -> bool {
        let refused = self.refused.lock().expect("refused lock");
        refused
            .get(&(*peer, *att))
            .is_some_and(|until| *until > Instant::now())
    }

    /// Whether to ask `peer` for a file `author` sent to a group.
    fn may_ask(&self, peer: &Key, what: &What, author: &Key) -> bool {
        let att = what.id();
        if self.has_refused(peer, att) {
            return false;
        }
        let online = self.online.lock().expect("online lock").contains(author);
        // Someone who left gives nothing any more.
        let gone = || {
            let m = self.message(what);
            m.is_none_or(|m| !self.store.in_chat(&m.contact, author).unwrap_or(false))
        };
        peer == author || !online || self.has_refused(author, att) || gone()
    }

    fn message(&self, what: &What) -> Option<Message> {
        let What::Att { msg, .. } = what else {
            return None;
        };
        self.store.message(msg).ok().flatten()
    }

    /// In a group: who sent the message.
    fn author(&self, what: &What) -> Option<Key> {
        self.message(what)?.from
    }

    /// Someone in a group didn't give us a file. False if that's final, because
    /// they're the one who sent it and it isn't the first time.
    fn try_others(&self, peer: &Key, what: &What, how_long: Duration) -> bool {
        let Some(author) = self.author(what) else {
            return false;
        };
        let id = what.id();
        if author == *peer {
            let mut t = self.tries(id);
            t.stalls += 1;
            if t.stalls >= MAX_STALLS {
                return false;
            }
            self.set_tries(id, Some(t));
        }
        self.refuse(peer, id, how_long);
        self.wake_all();
        true
    }

    /// Drops what's kept about someone we no longer talk to.
    pub(crate) fn forget(&self, peer: &Key) {
        self.set_online(peer, false);
        for lane in [Lane::Chat, Lane::Vault] {
            self.wake_handle(peer, lane).notify_one();
            self.wakes
                .lock()
                .expect("wakes lock")
                .remove(&(*peer, lane));
            let conn = self
                .conns
                .lock()
                .expect("conns lock")
                .remove(&(*peer, lane));
            if let Some(c) = conn {
                c.close(0u32.into(), b"removed");
            }
        }
        if self.store.forget_held(peer) {
            let _ = self.ui.send(UiEvent::Disk);
        }
    }

    /// Deletes files that no message has any more, or that left the vault.
    pub(crate) fn sweep(&self) {
        self.media.sweep_with(|| self.store.attachment_ids().ok());
        self.sweep_vault();
    }

    pub(crate) fn sweep_vault(&self) {
        if let Some(v) = self.vault.get() {
            v.media.sweep_with(|| self.store.vault_ids().ok());
        }
    }

    pub(crate) fn set_pace(&self, pace: Option<Duration>) {
        *self.pace.lock().expect("pace lock") = pace;
    }

    pub(crate) fn served(&self) -> Vec<(AttId, u64)> {
        self.served.lock().expect("served lock").clone()
    }

    pub(crate) fn cut(&self) {
        for (_, c) in self.conns.lock().expect("conns lock").drain() {
            c.close(1u32.into(), b"cut");
        }
    }

    pub(crate) fn conn_for(&self, contact: &Key, lane: Lane) -> Option<Connection> {
        self.conns
            .lock()
            .expect("conns lock")
            .get(&(*contact, lane))
            .filter(|c| c.close_reason().is_none())
            .cloned()
    }

    pub(crate) fn keep_conn(&self, contact: Key, lane: Lane, conn: Connection) {
        self.conns
            .lock()
            .expect("conns lock")
            .insert((contact, lane), conn);
    }

    fn announce(&self, contact: &Key, what: &What) {
        match what {
            What::Att { msg, .. } => {
                if let Ok(Some(m)) = self.store.message(msg) {
                    let _ = self.ui.send(UiEvent::Message(m));
                }
            }
            What::Vault(_) => {
                let _ = self.ui.send(UiEvent::Vault {
                    contact: *contact,
                    added: 0,
                });
            }
        }
    }

    fn progress(&self, contact: &Key, what: &What, done: u64, total: u64) {
        let contact = *contact;
        let _ = self.ui.send(match *what {
            What::Att { msg, att } => UiEvent::Progress {
                contact,
                msg,
                att,
                done,
                total,
            },
            What::Vault(item) => UiEvent::VaultProgress {
                contact,
                item,
                done,
                total,
            },
        });
    }

    fn media_for(&self, what: &What) -> Option<&MediaStore> {
        match what {
            What::Att { .. } => Some(&self.media),
            What::Vault(_) => self.vault.get().map(|v| &*v.media),
        }
    }

    /// Something of mine `peer` may have: its size, if all of it is here.
    fn offered(&self, peer: &Key, what: &What) -> Option<u64> {
        let size = match what {
            What::Att { msg, att } => self
                .store
                .message(msg)
                .ok()
                .flatten()
                .filter(|m| match m.contact == *peer {
                    true => m.from_me,
                    false => self.store.in_chat(&m.contact, peer).unwrap_or(false),
                })
                .and_then(|m| m.attachments.into_iter().find(|a| a.id == *att))
                .map(|a| a.size),
            What::Vault(id) => self
                .store
                .vault_row(id)
                .ok()
                .flatten()
                .filter(|r| r.mine && r.contact == *peer)
                .map(|r| r.item.size),
        }?;
        (self.media_for(what)?.len(what.id()) == Some(size)).then_some(size)
    }

    /// The size and hash of something of `contact`'s that should be downloaded now.
    fn wanted(&self, contact: &Key, what: &What) -> Option<(u64, [u8; 32])> {
        if !self.fetching(what) {
            return None;
        }
        match what {
            What::Att { msg, att } => self
                .store
                .message(msg)
                .ok()
                .flatten()
                .filter(|m| !m.from_me && self.store.in_chat(&m.contact, contact).unwrap_or(false))
                .and_then(|m| m.attachments.into_iter().find(|a| a.id == *att))
                .map(|a| (a.size, a.hash)),
            What::Vault(id) => self
                .store
                .vault_row(id)
                .ok()
                .flatten()
                .filter(|r| !r.mine && r.contact == *contact)
                .map(|r| (r.item.size, r.item.hash)),
        }
    }

    fn fetching(&self, what: &What) -> bool {
        match what {
            What::Att { att, .. } => {
                self.store.att_state(att).ok().flatten() == Some(AttState::Fetching)
            }
            What::Vault(id) => {
                let row = self.store.vault_row(id).ok().flatten();
                row.is_some_and(|r| r.state == VaultState::Fetching)
            }
        }
    }

    /// Notes how a download ended. False if what it was for is gone.
    fn ended(&self, what: &What, ok: bool) -> bool {
        match (what, ok) {
            (What::Att { att, .. }, true) => self.store.set_att_state(att, AttState::Done),
            (What::Att { att, .. }, false) => self.store.set_att_state(att, AttState::Failed),
            (What::Vault(id), true) => self.store.vault_set_state(id, VaultState::Done),
            (What::Vault(id), false) => self.store.vault_set_state(id, VaultState::Failed),
        }
        .unwrap_or(false)
    }

    fn tries(&self, att: &AttId) -> Tries {
        self.tries
            .lock()
            .expect("tries lock")
            .get(att)
            .copied()
            .unwrap_or_default()
    }

    fn set_tries(&self, att: &AttId, t: Option<Tries>) {
        let mut all = self.tries.lock().expect("tries lock");
        match t {
            Some(t) => all.insert(*att, t),
            None => all.remove(att),
        };
    }

    fn give_up(&self, contact: &Key, what: &What) {
        self.set_tries(what.id(), None);
        if let Some(m) = self.media_for(what) {
            m.remove(what.id());
        }
        if self.ended(what, false) {
            self.announce(contact, what);
        }
    }

    /// Serves `peer`'s requests on one connection until it closes.
    pub(crate) async fn serve(self: Arc<Self>, peer: Key, conn: Connection) {
        while let Ok((send, recv)) = conn.accept_bi().await {
            let me = self.clone();
            tokio::spawn(async move {
                let _ = me.serve_one(peer, send, recv).await;
            });
        }
    }

    async fn serve_one(
        &self,
        peer: Key,
        mut send: SendStream,
        mut recv: RecvStream,
    ) -> Result<(), FileError> {
        let (what, offset) = match read_ff(&mut recv).await? {
            FileFrame::Get { msg, att, offset } => (What::Att { msg, att }, offset),
            FileFrame::GetVault { item, offset } => (What::Vault(item), offset),
            _ => return Err(FileError::Bad),
        };
        self.served
            .lock()
            .expect("served lock")
            .push((*what.id(), offset));
        // Only what I sent to them, or what's in a group with them, and only if I have it all.
        let offer = self.offered(&peer, &what).filter(|size| offset <= *size);
        let (Some(size), Some(media)) = (offer, self.media_for(&what)) else {
            write_ff(&mut send, &FileFrame::NotFound).await?;
            let _ = send.finish();
            return Ok(());
        };
        write_ff(&mut send, &FileFrame::Ok { size }).await?;
        let mut at = offset;
        // In a group several may be fetching it: there's no one progress to show.
        let shown = match what {
            What::Att { msg, .. } => {
                let m = self.store.message(&msg).ok().flatten();
                m.is_some_and(|m| m.contact == peer)
            }
            What::Vault(_) => true,
        };
        let mut throttle = Throttle(None);
        while at < size {
            let end = (at + CHUNK as u64).min(size);
            let bytes = media.read(what.id(), at, end).map_err(|_| FileError::Bad)?;
            send.write_all(&bytes).await.map_err(|_| FileError::Lost)?;
            at = end;
            if shown && (throttle.due() || at == size) {
                self.progress(&peer, &what, at, size);
            }
            let pace = *self.pace.lock().expect("pace lock");
            if let Some(p) = pace {
                tokio::time::sleep(p).await;
            }
        }
        let _ = send.finish();
        let _ = send.stopped().await;
        Ok(())
    }

    /// Downloads one file from `contact`. Err only when the connection
    /// failed (try again later, resuming); every other outcome is final.
    pub(crate) async fn fetch_one(
        &self,
        conn: &Connection,
        contact: &Key,
        what: &What,
    ) -> Result<(), FileError> {
        let id = what.id();
        let Some(media) = self.media_for(what) else {
            return Ok(());
        };
        if !self.claimed.lock().expect("claimed lock").insert(*id) {
            return Ok(());
        }
        let _claim = Claim(self, *id);
        let author = self.author(what);
        // From someone who's only passing it on.
        let helped = author.is_some_and(|a| a != *contact);
        // Things may have changed since this was queued.
        if author.is_some_and(|a| !self.may_ask(contact, what, &a)) {
            return Ok(());
        }
        let chat = match what {
            What::Att { msg, .. } => self.store.message(msg).ok().flatten(),
            What::Vault(_) => None,
        };
        let chat = chat.map_or(*contact, |m| m.contact);
        loop {
            let Some((want_size, want_hash)) = self.wanted(contact, what) else {
                return Ok(());
            };
            let mut w = match media.writer(id) {
                Ok(w) => w,
                Err(_) if self.disk_is_full() => return Err(FileError::Lost),
                Err(_) => {
                    self.give_up(contact, what);
                    return Ok(());
                }
            };
            let start = w.offset();
            let Some((size, mut recv)) = open_get(conn, *what, start).await? else {
                drop(w);
                if !self.try_others(contact, what, ASK_AGAIN) {
                    self.give_up(contact, what);
                }
                return Ok(());
            };
            let mut done = start;
            let mut bad = size != want_size;
            let mut throttle = Throttle(None);
            let mut next_check = done + CHECK_EVERY;
            let mut buf = vec![0u8; CHUNK];
            while !bad && done < size {
                let want = ((size - done) as usize).min(buf.len());
                let n = match recv.read(&mut buf[..want]).await {
                    Ok(Some(n)) => n,
                    _ if helped => {
                        drop(w);
                        if done == start {
                            self.try_others(contact, what, ASK_AGAIN);
                        }
                        return Err(FileError::Lost);
                    }
                    _ => {
                        let mut t = self.tries(id);
                        t.stalls = if done == start { t.stalls + 1 } else { 0 };
                        if t.stalls >= MAX_STALLS {
                            drop(w);
                            self.give_up(contact, what);
                            return Ok(());
                        }
                        self.set_tries(id, Some(t));
                        return Err(FileError::Lost);
                    }
                };
                if let Err(e) = w.write(&buf[..n]) {
                    if matches!(e, MediaError::TooLarge) {
                        bad = true;
                        break;
                    }
                    drop(w);
                    if self.disk_is_full() {
                        // What's here is kept for when there's room.
                        return Err(FileError::Lost);
                    }
                    self.give_up(contact, what);
                    return Ok(());
                }
                done += n as u64;
                if throttle.due() {
                    self.progress(&chat, what, done, size);
                }
                if done >= next_check {
                    next_check = done + CHECK_EVERY;
                    // Deleted meanwhile: stop and drop what we have.
                    if !self.fetching(what) {
                        drop(w);
                        media.remove(id);
                        return Ok(());
                    }
                }
            }
            let result = if bad {
                drop(w);
                media.remove(id);
                Err(MediaError::Mismatch)
            } else {
                w.finish(want_size, want_hash)
            };
            match result {
                Ok(()) => {
                    self.set_tries(id, None);
                    if self.ended(what, true) {
                        self.progress(&chat, what, size, size);
                        self.announce(contact, what);
                    } else {
                        // The message went away while the last bytes came in.
                        media.remove(id);
                    }
                    return Ok(());
                }
                Err(MediaError::Mismatch) if helped => {
                    media.remove(id);
                    self.try_others(contact, what, BAD_COPY);
                    return Ok(());
                }
                Err(MediaError::Mismatch) if self.tries(id).mismatches == 0 => {
                    // Maybe damaged on the way: once more, from the start.
                    let mut t = self.tries(id);
                    t.mismatches += 1;
                    self.set_tries(id, Some(t));
                    media.remove(id);
                }
                Err(_) => {
                    self.give_up(contact, what);
                    return Ok(());
                }
            }
        }
    }

    /// Asks for a failed attachment again.
    pub(crate) fn retry(&self, contact: &Key, att: &AttId) {
        if self.store.att_state(att).ok().flatten() == Some(AttState::Failed)
            && self
                .store
                .set_att_state(att, AttState::Fetching)
                .unwrap_or(false)
        {
            self.refused
                .lock()
                .expect("refused lock")
                .retain(|(_, a), _| a != att);
            self.wake_chat(contact);
        }
    }

    /// Asks for a vault file that was waiting for a yes, or failed.
    pub(crate) fn vault_download(&self, id: &VaultId) {
        let Ok(Some(r)) = self.store.vault_row(id) else {
            return;
        };
        let asked = !r.mine
            && !r.gone
            && matches!(r.state, VaultState::Waiting | VaultState::Failed)
            && self
                .store
                .vault_set_state(id, VaultState::Fetching)
                .unwrap_or(false);
        if asked {
            self.announce(&r.contact, &What::Vault(*id));
            self.wake(&r.contact);
        }
    }

    fn free(&self) -> Option<u64> {
        self.vault.get().and_then(|v| (v.free)())
    }

    fn disk_is_full(&self) -> bool {
        self.free().is_some_and(|f| f < DISK_SPARE)
    }

    /// What to download next, as far as there's room for it.
    pub(crate) fn queue(&self, contact: &Key, lane: Lane) -> Vec<What> {
        let (mut next, mut held) = self.line_up(contact, lane);
        if !next.is_empty() {
            let mut room = self.free().map(|f| f.saturating_sub(DISK_SPARE));
            next.retain(|what| {
                let Some((size, _)) = self.wanted(contact, what) else {
                    return true;
                };
                let here = self.media_for(what).map_or(0, |m| m.stored(what.id()));
                let left = size.saturating_sub(here);
                if room.is_none_or(|r| r >= left) {
                    room = room.map(|r| r - left);
                    return true;
                }
                held.push(NoRoom {
                    id: *what.id(),
                    size,
                    theirs: self.author(what).is_none_or(|a| a == *contact),
                });
                false
            });
        }
        if self.store.set_held(contact, lane, held) {
            let _ = self.ui.send(UiEvent::Disk);
        }
        next
    }

    /// What's to be downloaded, and what isn't only because of the disk. Vault
    /// files that may come by themselves are picked here, so more follow once
    /// there's room.
    fn line_up(&self, contact: &Key, lane: Lane) -> (Vec<What>, Vec<NoRoom>) {
        match (lane, self.vault.get()) {
            (Lane::Chat, _) => {
                let q = self.store.fetch_queue(contact).unwrap_or_default();
                let mut out: Vec<_> = q
                    .into_iter()
                    .map(|(msg, att)| What::Att { msg, att })
                    .collect();
                for g in self.store.groups_with(contact).unwrap_or_default() {
                    for (msg, att) in self.store.fetch_queue(&g).unwrap_or_default() {
                        let what = What::Att { msg, att };
                        let free = !self.claimed.lock().expect("claimed lock").contains(&att);
                        let ask = |a| self.may_ask(contact, &what, &a);
                        if free && self.author(&what).is_some_and(ask) {
                            out.push(what);
                        }
                    }
                }
                (out, vec![])
            }
            (Lane::Vault, None) => (vec![], vec![]),
            (Lane::Vault, Some(v)) => {
                let (next, short, picked) = self
                    .store
                    .vault_queue(contact, (v.free)())
                    .unwrap_or_default();
                if picked {
                    let _ = self.ui.send(UiEvent::Vault {
                        contact: *contact,
                        added: 0,
                    });
                }
                let held = short.into_iter().map(|(id, size)| NoRoom {
                    id,
                    size,
                    theirs: true,
                });
                (next.into_iter().map(What::Vault).collect(), held.collect())
            }
        }
    }
}
