//! One chat session with one contact over one bidirectional stream.
//!
//! Each side sends `Hello`, then every pending outbox event in order, then new
//! events as they're queued. Every received event is applied and acked, even an
//! invalid one, so a bad event never blocks the queue.

use std::collections::HashSet;
use std::sync::Arc;

use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::sync::{mpsc, Notify};

use crate::apply::{apply_remote, mark_delivered, ApplyError};
use crate::messenger::{UiEvent, UiTx};
use crate::model::Key;
use crate::store::{Store, StoreError};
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
    let (ack_tx, ack_rx) = mpsc::unbounded_channel();
    tokio::select! {
        r = writer(send, store.clone(), contact, outbox, ack_rx) => r,
        r = reader(recv, store, contact, ui, ack_tx) => r,
    }
}

async fn writer(
    mut send: SendStream,
    store: Arc<Store>,
    contact: Key,
    outbox: Arc<Notify>,
    mut acks: mpsc::UnboundedReceiver<[u8; 16]>,
) -> Result<(), SyncError> {
    write_frame(
        &mut send,
        &Frame::Hello {
            version: PROTOCOL_VERSION,
        },
    )
    .await?;
    let mut sent: HashSet<[u8; 16]> = HashSet::new();
    loop {
        // Register interest before reading the outbox, so nothing queued in
        // between is missed.
        let notified = outbox.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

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
            id = acks.recv() => {
                let Some(id) = id else { return Ok(()) };
                write_frame(&mut send, &Frame::Ack { id }).await?;
                while let Ok(id) = acks.try_recv() {
                    write_frame(&mut send, &Frame::Ack { id }).await?;
                }
            }
        }
    }
}

async fn reader(
    mut recv: RecvStream,
    store: Arc<Store>,
    contact: Key,
    ui: UiTx,
    acks: mpsc::UnboundedSender<[u8; 16]>,
) -> Result<(), SyncError> {
    loop {
        let frame = match read_frame(&mut recv).await {
            Ok(f) => f,
            Err(WireError::UnknownEvent(id)) => {
                let _ = acks.send(id);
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
                let _ = acks.send(ev.id);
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
            Frame::Done => return Ok(()),
        }
    }
}
