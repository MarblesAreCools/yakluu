//! One chat session with one contact over one bidirectional stream.
//!
//! Each side sends `Hello`, then every pending outbox event in order, then new
//! events as they're queued. Every received event is applied and acked, even an
//! invalid one, so a bad event never blocks the queue.
//!
//! Custom emoji go beside the outbox: each side sends its whole list when the
//! session starts and whenever it changes, and asks for the pictures it lacks one
//! at a time, so messages get through in between. Nothing is lost if the other
//! app is too old to know these frames: it gets the list again once updated.
//! The vault's lists travel the same way, and its files over `yakluu/files/1`.

use std::collections::HashSet;
use std::sync::Arc;

use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::sync::{mpsc, Notify};

use crate::apply::{apply_remote, mark_delivered, ApplyError};
use crate::emoji::{check_image, hash_of, valid_list, EmojiHash, EmojiRef};
use crate::messenger::{UiEvent, UiTx};
use crate::model::{now_ms, Key};
use crate::store::{Store, StoreError};
use crate::vault::{valid_items, VaultId, VaultItem, MAX_VAULT_ITEMS, VAULT_BATCH};
use crate::wire::{read_frame, write_frame, Frame, WireError, PROTOCOL_VERSION};

#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    #[error(transparent)]
    Wire(#[from] WireError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl From<ApplyError> for SyncError {
    fn from(e: ApplyError) -> Self {
        match e {
            ApplyError::Store(e) => SyncError::Store(e),
            _ => SyncError::Wire(WireError::Malformed),
        }
    }
}

/// What the reader asks the writer to send.
enum Out {
    Ack([u8; 16]),
    Want(EmojiHash),
    Image(EmojiHash),
}

/// Runs until the connection drops or the peer misbehaves.
pub async fn run_sync(
    conn: Connection,
    dialer: bool,
    store: Arc<Store>,
    contact: Key,
    ui: UiTx,
    outbox: Arc<Notify>,
) -> Result<(), SyncError> {
    let (send, recv) = if dialer {
        conn.open_bi().await
    } else {
        conn.accept_bi().await
    }
    .map_err(|_| WireError::Closed)?;
    let (out_tx, out_rx) = mpsc::unbounded_channel();
    tokio::select! {
        r = writer(send, store.clone(), contact, outbox, out_rx) => r,
        r = reader(recv, store, contact, ui, out_tx) => r,
    }
}

async fn writer(
    mut send: SendStream,
    store: Arc<Store>,
    contact: Key,
    outbox: Arc<Notify>,
    mut out: mpsc::UnboundedReceiver<Out>,
) -> Result<(), SyncError> {
    write_frame(
        &mut send,
        &Frame::Hello {
            version: PROTOCOL_VERSION,
        },
    )
    .await?;
    let mut sent: HashSet<[u8; 16]> = HashSet::new();
    let mut emojis: Option<Vec<EmojiRef>> = None;
    let mut vault = VaultSent::default();
    loop {
        // Register interest before reading the outbox, so nothing queued in
        // between is missed.
        let notified = outbox.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        let list = store.my_emojis()?;
        if emojis.as_ref() != Some(&list) {
            write_frame(&mut send, &Frame::Emojis { list: list.clone() }).await?;
            emojis = Some(list);
        }

        vault.send(&mut send, &store, &contact).await?;

        let pending = store.pending(&contact)?;
        let ids: HashSet<_> = pending.iter().map(|e| e.id).collect();
        sent.retain(|id| ids.contains(id));
        for ev in pending {
            if sent.insert(ev.id) {
                write_frame(&mut send, &Frame::Event(ev)).await?;
            }
        }

        tokio::select! {
            _ = &mut notified => {}
            o = out.recv() => {
                let Some(o) = o else { return Ok(()) };
                write_out(&mut send, &store, o).await?;
                while let Ok(o) = out.try_recv() {
                    write_out(&mut send, &store, o).await?;
                }
            }
        }
    }
}

/// What this session has told the contact about the vault.
#[derive(Default)]
struct VaultSent {
    rev: Option<u64>,
    items: Option<Vec<VaultItem>>,
    have: Option<Vec<VaultId>>,
}

impl VaultSent {
    /// Sends my list and what I have of theirs, if they changed.
    async fn send(
        &mut self,
        send: &mut SendStream,
        store: &Store,
        contact: &Key,
    ) -> Result<(), SyncError> {
        let rev = store.vault_rev();
        if self.rev == Some(rev) {
            return Ok(());
        }
        self.rev = Some(rev);
        let items = store.vault_mine(contact)?;
        if self.items.as_ref() != Some(&items) {
            let mut rest = &items[..];
            loop {
                let (now, later) = rest.split_at(rest.len().min(VAULT_BATCH));
                rest = later;
                let more = !rest.is_empty();
                let items = now.to_vec();
                write_frame(send, &Frame::Vault { items, more }).await?;
                if !more {
                    break;
                }
            }
            self.items = Some(items);
        }
        let ids = store.vault_have(contact)?;
        if self.have.as_ref() != Some(&ids) {
            write_frame(send, &Frame::VaultHave { ids: ids.clone() }).await?;
            self.have = Some(ids);
        }
        Ok(())
    }
}

async fn write_out(send: &mut SendStream, store: &Store, out: Out) -> Result<(), SyncError> {
    let frame = match out {
        Out::Ack(id) => Frame::Ack { id },
        Out::Want(hash) => Frame::WantEmoji { hash },
        Out::Image(hash) => {
            // Only what I offer them: a hash alone gets nothing else out of here.
            let offered = store.my_emojis()?.iter().any(|e| e.hash == hash);
            let data = if offered {
                store.emoji_image(&hash)?
            } else {
                None
            };
            Frame::EmojiImage { hash, data }
        }
    };
    Ok(write_frame(send, &frame).await?)
}

/// Asks for the next picture on the contact's list that isn't here, once per session.
fn want_next(
    store: &Store,
    contact: &Key,
    asked: &mut HashSet<EmojiHash>,
    out: &mpsc::UnboundedSender<Out>,
) -> Result<(), SyncError> {
    let missing = store.missing_emoji_images(contact)?;
    if let Some(hash) = missing.into_iter().find(|h| asked.insert(*h)) {
        let _ = out.send(Out::Want(hash));
    }
    Ok(())
}

async fn reader(
    mut recv: RecvStream,
    store: Arc<Store>,
    contact: Key,
    ui: UiTx,
    out: mpsc::UnboundedSender<Out>,
) -> Result<(), SyncError> {
    // Pictures asked for in this session.
    let mut asked: HashSet<EmojiHash> = HashSet::new();
    // A vault list on its way in.
    let mut listed: Vec<VaultItem> = Vec::new();
    loop {
        let frame = match read_frame(&mut recv).await {
            Ok(f) => f,
            Err(WireError::UnknownEvent(id)) => {
                let _ = out.send(Out::Ack(id));
                continue;
            }
            Err(WireError::UnknownFrame) => continue,
            Err(e) => return Err(e.into()),
        };
        match frame {
            Frame::Hello { .. } => {}
            Frame::Event(ev) => {
                match apply_remote(&store, &contact, &ev) {
                    Ok(applied) => {
                        for id in applied.changed {
                            if let Some(m) = store.message(&id)? {
                                let _ = ui.send(UiEvent::Message(m));
                                if applied.inserted.contains(&id) {
                                    let _ = ui.send(UiEvent::Arrived { contact, id });
                                }
                            }
                        }
                        for id in applied.removed {
                            let _ = ui.send(UiEvent::MessageRemoved { contact, id });
                        }
                        if applied.profile {
                            if let Some(c) = store.contact(&contact)? {
                                let _ = ui.send(UiEvent::Contact(c));
                            }
                        }
                    }
                    Err(ApplyError::Store(e)) => return Err(e.into()),
                    Err(_) => {} // Invalid or not allowed: ack and ignore.
                }
                let _ = out.send(Out::Ack(ev.id));
            }
            Frame::Ack { id } => {
                store.ack(&contact, &id)?;
                let ours = store.message(&id)?.is_some_and(|m| m.contact == contact);
                if ours {
                    if let Some(m) = mark_delivered(&store, &id)? {
                        let _ = ui.send(UiEvent::Message(m));
                    }
                }
            }
            Frame::Emojis { list } => {
                if valid_list(&list) {
                    // Usually the same as last time: every connection starts with it.
                    if store.contact_emojis(&contact)? != list {
                        store.set_contact_emojis(&contact, &list)?;
                        let _ = ui.send(UiEvent::Emojis {
                            contact,
                            picture: None,
                        });
                    }
                    want_next(&store, &contact, &mut asked, &out)?;
                }
            }
            Frame::WantEmoji { hash } => {
                let _ = out.send(Out::Image(hash));
            }
            Frame::EmojiImage { hash, data } => {
                if !asked.contains(&hash) {
                    continue;
                }
                let good = data.filter(|d| hash_of(d) == hash && check_image(d).is_some());
                if let Some(d) = good {
                    store.save_emoji_image(&hash, &d, now_ms())?;
                    let _ = ui.send(UiEvent::Emojis {
                        contact,
                        picture: Some(hash),
                    });
                }
                want_next(&store, &contact, &mut asked, &out)?;
            }
            Frame::Vault { items, more } => {
                // One too many is enough to refuse the list, however long it goes on.
                let room = (MAX_VAULT_ITEMS + 1).saturating_sub(listed.len());
                listed.extend(items.into_iter().take(room));
                if more {
                    continue;
                }
                let items = std::mem::take(&mut listed);
                if !valid_items(&items) {
                    continue;
                }
                let change = store.vault_merge(&contact, &items, now_ms())?;
                if change.changed {
                    let added = change.added.len() as u32;
                    let _ = ui.send(UiEvent::Vault { contact, added });
                }
            }
            Frame::VaultHave { ids } => {
                let ids = &ids[..ids.len().min(MAX_VAULT_ITEMS)];
                if store.vault_set_delivered(&contact, ids)? {
                    let _ = ui.send(UiEvent::Vault { contact, added: 0 });
                }
            }
            Frame::Done => return Ok(()),
        }
    }
}
