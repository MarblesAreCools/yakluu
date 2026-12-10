//! Attachment bytes between contacts, on their own protocol (`yakluu/files/1`).
//!
//! The receiver pulls: on a new stream it sends `Get { msg, att, offset }` and
//! the sender answers `Ok { size }` followed by the bytes from `offset` to the
//! end, or `NotFound`. The sender only serves a file of its own message to the
//! contact that message went to. The receiver writes as bytes arrive (so a cut
//! connection resumes from what it has) and checks size and BLAKE3 at the end.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::endpoint::{Connection, RecvStream, SendStream};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::media::{MediaError, MediaStore, CHUNK};
use crate::messenger::{UiEvent, UiTx};
use crate::model::{AttId, AttState, Key, MsgId};
use crate::store::Store;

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

/// Asks for a file from `offset`. Some((size, bytes to come)) or None if the peer won't serve it.
async fn open_get(
    conn: &Connection,
    msg: &MsgId,
    att: &AttId,
    offset: u64,
) -> Result<Option<(u64, RecvStream)>, FileError> {
    let (mut send, mut recv) = conn.open_bi().await.map_err(|_| FileError::Lost)?;
    let get = FileFrame::Get {
        msg: *msg,
        att: *att,
        offset,
    };
    write_ff(&mut send, &get).await?;
    let _ = send.finish();
    match read_ff(&mut recv).await? {
        FileFrame::Ok { size } => Ok(Some((size, recv))),
        FileFrame::NotFound => Ok(None),
        FileFrame::Get { .. } => Err(FileError::Bad),
    }
}

/// Asks for a file and reads only the answer: its size, or None if refused.
pub async fn request(
    conn: &Connection,
    msg: &MsgId,
    att: &AttId,
    offset: u64,
) -> Result<Option<u64>, FileError> {
    Ok(open_get(conn, msg, att, offset)
        .await?
        .map(|(size, _)| size))
}

/// File transfer state shared by the messenger's tasks.
pub struct Files {
    pub(crate) store: Arc<Store>,
    pub(crate) media: Arc<MediaStore>,
    ui: UiTx,
    wakes: Mutex<HashMap<Key, Arc<Notify>>>,
    /// Open download connections, by contact.
    conns: Mutex<HashMap<Key, Connection>>,
    pace: Mutex<Option<Duration>>,
    served: Mutex<Vec<(AttId, u64)>>,
    /// Per download: tries in a row that ended early with nothing new, and
    /// mismatches so far (kept across reconnects).
    tries: Mutex<HashMap<AttId, Tries>>,
}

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
            ui,
            wakes: Mutex::new(HashMap::new()),
            conns: Mutex::new(HashMap::new()),
            pace: Mutex::new(None),
            served: Mutex::new(Vec::new()),
            tries: Mutex::new(HashMap::new()),
        }
    }

    pub(crate) fn wake_handle(&self, contact: &Key) -> Arc<Notify> {
        self.wakes
            .lock()
            .expect("wakes lock")
            .entry(*contact)
            .or_default()
            .clone()
    }

    /// Something to fetch from `contact` may have changed.
    pub(crate) fn wake(&self, contact: &Key) {
        self.wake_handle(contact).notify_one();
    }

    /// Deletes files no message has any more.
    pub(crate) fn sweep(&self) {
        if let Ok(keep) = self.store.attachment_ids() {
            self.media.sweep(&keep);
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

    pub(crate) fn conn_for(&self, contact: &Key) -> Option<Connection> {
        self.conns
            .lock()
            .expect("conns lock")
            .get(contact)
            .filter(|c| c.close_reason().is_none())
            .cloned()
    }

    pub(crate) fn keep_conn(&self, contact: Key, conn: Connection) {
        self.conns.lock().expect("conns lock").insert(contact, conn);
    }

    fn announce(&self, msg: &MsgId) {
        if let Ok(Some(m)) = self.store.message(msg) {
            let _ = self.ui.send(UiEvent::Message(m));
        }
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

    fn give_up(&self, msg: &MsgId, att: &AttId) {
        self.set_tries(att, None);
        self.media.remove(att);
        if self
            .store
            .set_att_state(att, AttState::Failed)
            .unwrap_or(false)
        {
            self.announce(msg);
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
        let FileFrame::Get { msg, att, offset } = read_ff(&mut recv).await? else {
            return Err(FileError::Bad);
        };
        self.served.lock().expect("served lock").push((att, offset));
        // Only my own message's file, only to the contact it went to, only if I have it all.
        let size = self
            .store
            .message(&msg)
            .ok()
            .flatten()
            .filter(|m| m.from_me && m.contact == peer)
            .and_then(|m| m.attachments.into_iter().find(|a| a.id == att))
            .filter(|a| self.media.len(&att) == Some(a.size) && offset <= a.size)
            .map(|a| a.size);
        let Some(size) = size else {
            write_ff(&mut send, &FileFrame::NotFound).await?;
            let _ = send.finish();
            return Ok(());
        };
        write_ff(&mut send, &FileFrame::Ok { size }).await?;
        let mut at = offset;
        let mut throttle = Throttle(None);
        while at < size {
            let end = (at + CHUNK as u64).min(size);
            let bytes = self.media.read(&att, at, end).map_err(|_| FileError::Bad)?;
            send.write_all(&bytes).await.map_err(|_| FileError::Lost)?;
            at = end;
            if throttle.due() || at == size {
                let _ = self.ui.send(UiEvent::Progress {
                    contact: peer,
                    msg,
                    att,
                    done: at,
                    total: size,
                });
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

    /// Downloads one attachment from `contact`. Err only when the connection
    /// failed (try again later, resuming); every other outcome is final.
    pub(crate) async fn fetch_one(
        &self,
        conn: &Connection,
        contact: &Key,
        msg: &MsgId,
        att: &AttId,
    ) -> Result<(), FileError> {
        let Some(meta) = self
            .store
            .message(msg)
            .ok()
            .flatten()
            .filter(|m| !m.from_me && m.contact == *contact)
            .and_then(|m| m.attachments.into_iter().find(|a| a.id == *att))
        else {
            return Ok(());
        };
        loop {
            if self.store.att_state(att).ok().flatten() != Some(AttState::Fetching) {
                return Ok(());
            }
            let mut w = match self.media.writer(att) {
                Ok(w) => w,
                Err(_) => {
                    self.give_up(msg, att);
                    return Ok(());
                }
            };
            let start = w.offset();
            let Some((size, mut recv)) = open_get(conn, msg, att, start).await? else {
                drop(w);
                self.give_up(msg, att);
                return Ok(());
            };
            let mut done = start;
            let mut bad = size != meta.size;
            let mut throttle = Throttle(None);
            let mut next_check = done + CHECK_EVERY;
            let mut buf = vec![0u8; CHUNK];
            while !bad && done < size {
                let want = ((size - done) as usize).min(buf.len());
                let n = match recv.read(&mut buf[..want]).await {
                    Ok(Some(n)) => n,
                    _ => {
                        let mut t = self.tries(att);
                        t.stalls = if done == start { t.stalls + 1 } else { 0 };
                        if t.stalls >= MAX_STALLS {
                            drop(w);
                            self.give_up(msg, att);
                            return Ok(());
                        }
                        self.set_tries(att, Some(t));
                        return Err(FileError::Lost);
                    }
                };
                if let Err(e) = w.write(&buf[..n]) {
                    if matches!(e, MediaError::TooLarge) {
                        bad = true;
                        break;
                    }
                    drop(w);
                    self.give_up(msg, att);
                    return Ok(());
                }
                done += n as u64;
                if throttle.due() {
                    let _ = self.ui.send(UiEvent::Progress {
                        contact: *contact,
                        msg: *msg,
                        att: *att,
                        done,
                        total: size,
                    });
                }
                if done >= next_check {
                    next_check = done + CHECK_EVERY;
                    // Deleted meanwhile: stop and drop what we have.
                    if self.store.att_state(att).ok().flatten().is_none() {
                        drop(w);
                        self.media.remove(att);
                        return Ok(());
                    }
                }
            }
            let result = if bad {
                drop(w);
                self.media.remove(att);
                Err(MediaError::Mismatch)
            } else {
                w.finish(meta.size, meta.hash)
            };
            match result {
                Ok(()) => {
                    self.set_tries(att, None);
                    if self
                        .store
                        .set_att_state(att, AttState::Done)
                        .unwrap_or(false)
                    {
                        let _ = self.ui.send(UiEvent::Progress {
                            contact: *contact,
                            msg: *msg,
                            att: *att,
                            done: size,
                            total: size,
                        });
                        self.announce(msg);
                    } else {
                        // The message went away while the last bytes came in.
                        self.media.remove(att);
                    }
                    return Ok(());
                }
                Err(MediaError::Mismatch) if self.tries(att).mismatches == 0 => {
                    // Maybe damaged on the way: once more, from the start.
                    let mut t = self.tries(att);
                    t.mismatches += 1;
                    self.set_tries(att, Some(t));
                    self.media.remove(att);
                }
                Err(_) => {
                    self.give_up(msg, att);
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
            self.wake(contact);
        }
    }
}
