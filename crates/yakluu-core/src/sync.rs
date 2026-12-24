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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use iroh::endpoint::{Connection, RecvStream, SendStream};
use tokio::sync::{mpsc, Notify};

use crate::apply::{apply_remote, mark_delivered, ApplyError};
use crate::emoji::{check_image, hash_of, valid_list, EmojiHash, EmojiRef};
use crate::game::MAX_MOVE;
use crate::live::{valid_offers, LiveFile, LiveId, LiveOffer, LiveRow, LIVE_BATCH, MAX_LIVE_FILES};
use crate::messenger::{UiEvent, UiTx};
use crate::model::{now_ms, EventBody, Key};
use crate::store::{Store, StoreError};
use crate::vault::{valid_items, VaultId, VaultItem, MAX_VAULT_ITEMS, VAULT_BATCH};
use crate::wire::{
    read_frame, write_frame, Frame, WireError, GAMES_SINCE, GROUPS_SINCE, PROTOCOL_VERSION,
};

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
    /// Something I send changed: look again.
    Look,
    /// The version they speak.
    Version(u32),
    Ack([u8; 16]),
    Want(EmojiHash),
    Image(EmojiHash),
}

/// Runs until the connection drops or the peer misbehaves. `passed` is told when
/// there may be something for others in a group.
pub async fn run_sync(
    conn: Connection,
    dialer: bool,
    store: Arc<Store>,
    contact: Key,
    ui: UiTx,
    outbox: Arc<Notify>,
    passed: Arc<Notify>,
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
        r = reader(recv, store, contact, ui, out_tx, passed) => r,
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
    let mut version = 0;
    let mut disk = false;
    loop {
        // Register interest before reading the outbox, so nothing queued in
        // between is missed.
        let notified = outbox.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();

        // First: these can't wait.
        for (game, data) in store.take_plays(&contact) {
            if version >= GAMES_SINCE {
                write_frame(&mut send, &Frame::Play { game, data }).await?;
            }
        }

        let list = store.my_emojis()?;
        if emojis.as_ref() != Some(&list) {
            write_frame(&mut send, &Frame::Emojis { list: list.clone() }).await?;
            emojis = Some(list);
        }

        vault.send(&mut send, &store, &contact).await?;

        let full = store.holds_from(&contact);
        if disk != full {
            write_frame(&mut send, &Frame::Disk { full }).await?;
            disk = full;
        }

        let pending = store.pending(&contact)?;
        // Some wait until the other side's Hello says it knows them.
        let ready = |b: &EventBody| match b {
            EventBody::Move { .. } => version >= GAMES_SINCE,
            EventBody::Group(s) => {
                version >= GAMES_SINCE || (version >= GROUPS_SINCE && !s.is_move())
            }
            _ => true,
        };
        let ids: HashSet<_> = pending.iter().map(|e| e.id).collect();
        sent.retain(|id| ids.contains(id));
        for ev in pending {
            if ready(&ev.body) && sent.insert(ev.id) {
                write_frame(&mut send, &Frame::Event(ev)).await?;
            }
        }

        tokio::select! {
            _ = &mut notified => {}
            o = out.recv() => {
                let Some(o) = o else { return Ok(()) };
                let mut next = Some(o);
                while let Some(o) = next {
                    match o {
                        Out::Version(v) => version = v,
                        o => write_out(&mut send, &store, o).await?,
                    }
                    next = out.try_recv().ok();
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
    offers: Option<Vec<LiveOffer>>,
    live: HashMap<LiveId, Vec<LiveFile>>,
}

impl VaultSent {
    /// Sends my list and what I have of theirs, if they changed, and the same
    /// for live folders. Those come first, so their files aren't news.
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
        let offers = store.live_offers(contact)?;
        if self.offers.as_ref() != Some(&offers) {
            let frame = Frame::Live {
                offers: offers.clone(),
            };
            write_frame(send, &frame).await?;
            self.offers = Some(offers);
        }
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
        let lists: HashMap<_, _> = store.live_lists(contact)?.into_iter().collect();
        for (id, files) in &lists {
            if self.live.get(id) == Some(files) {
                continue;
            }
            let mut rest = &files[..];
            loop {
                let (now, later) = rest.split_at(rest.len().min(LIVE_BATCH));
                rest = later;
                let frame = Frame::LiveFiles {
                    id: *id,
                    files: now.to_vec(),
                    more: !rest.is_empty(),
                };
                write_frame(send, &frame).await?;
                if rest.is_empty() {
                    break;
                }
            }
        }
        // One I stopped sending goes again if it comes back.
        self.live = lists;
        Ok(())
    }
}

async fn write_out(send: &mut SendStream, store: &Store, out: Out) -> Result<(), SyncError> {
    let frame = match out {
        Out::Version(_) | Out::Look => return Ok(()),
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
    passed: Arc<Notify>,
) -> Result<(), SyncError> {
    // Pictures asked for in this session.
    let mut asked: HashSet<EmojiHash> = HashSet::new();
    // A vault list on its way in.
    let mut listed: Vec<VaultItem> = Vec::new();
    // The same for a live folder.
    let mut live: (LiveId, Vec<LiveFile>) = Default::default();
    // They'd say so again.
    if store.set_their_disk(&contact, false) {
        let _ = ui.send(UiEvent::Disk);
    }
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
            Frame::Hello { version } => {
                let _ = out.send(Out::Version(version));
            }
            Frame::Event(ev) => {
                // We only share a group: what's private waits with them, unconfirmed,
                // until they're a contact.
                let private = !matches!(ev.body, EventBody::Group(_));
                if private && store.contact(&contact)?.is_none() {
                    continue;
                }
                match apply_remote(&store, &contact, &ev) {
                    Ok(applied) => {
                        let chat = applied.chat.unwrap_or(contact);
                        for id in applied.changed {
                            if let Some(m) = store.message(&id)? {
                                let _ = ui.send(UiEvent::Message(m));
                                if applied.inserted.contains(&id) {
                                    let _ = ui.send(UiEvent::Arrived { contact: chat, id });
                                }
                            }
                        }
                        for (game, mv) in applied.moves {
                            let contact = chat;
                            let _ = ui.send(UiEvent::Move { contact, game, mv });
                        }
                        for id in applied.removed {
                            let _ = ui.send(UiEvent::MessageRemoved { contact: chat, id });
                        }
                        if applied.profile {
                            if let Some(c) = store.contact(&contact)? {
                                let _ = ui.send(UiEvent::Contact(c));
                            }
                        }
                        if applied.passed_on || !applied.groups.is_empty() {
                            passed.notify_one();
                        }
                        for id in applied.groups {
                            let _ = ui.send(UiEvent::Group { id });
                        }
                    }
                    Err(ApplyError::Store(e)) => return Err(e.into()),
                    // An invitation I can't take yet: it waits with them too.
                    Err(ApplyError::NotYet) => continue,
                    Err(_) => {} // Invalid or not allowed: ack and ignore.
                }
                let _ = out.send(Out::Ack(ev.id));
            }
            Frame::Ack { id } => {
                store.ack(&contact, &id)?;
                let Some(m) = store.message(&id)? else {
                    continue;
                };
                // In a group it's delivered once everyone has it.
                let mine = m.from_me && store.group(&m.contact)?.is_some();
                if mine && !store.waiting_for(&id)?.is_empty() {
                    let _ = ui.send(UiEvent::Message(m));
                } else if mine || m.contact == contact {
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
            Frame::Vault { .. } | Frame::VaultHave { .. } if store.contact(&contact)?.is_none() => {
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
                    // Every save in a live folder is one: only the folder is news.
                    let folders = store.live_rows()?;
                    let news = |i: &&VaultItem| {
                        let of = |r: &LiveRow| r.contact == contact && Some(r.id) == i.live;
                        change.added.contains(&i.id) && !folders.iter().any(of)
                    };
                    let added = items.iter().filter(news).count() as u32;
                    let _ = ui.send(UiEvent::Vault { contact, added });
                }
            }
            Frame::Play { game, data } => {
                if data.len() <= MAX_MOVE && store.game_with(&game, &contact)?.is_some() {
                    let from = contact;
                    let _ = ui.send(UiEvent::Play { from, game, data });
                }
            }
            Frame::Disk { full } => {
                if store.set_their_disk(&contact, full) {
                    let _ = ui.send(UiEvent::Disk);
                }
            }
            Frame::VaultHave { ids } => {
                let ids = &ids[..ids.len().min(MAX_VAULT_ITEMS)];
                if store.vault_set_delivered(&contact, ids)? {
                    let _ = ui.send(UiEvent::Vault { contact, added: 0 });
                }
            }
            Frame::Live { .. } | Frame::LiveFiles { .. } if store.contact(&contact)?.is_none() => {}
            Frame::Live { offers } => {
                if !valid_offers(&offers) {
                    continue;
                }
                let (added, changed) = store.live_merge(&contact, &offers, now_ms())?;
                if changed {
                    // What I may send of them could have changed too.
                    let _ = out.send(Out::Look);
                    let _ = ui.send(UiEvent::Vault { contact, added });
                }
            }
            Frame::LiveFiles { id, files, more } => {
                if live.0 != id {
                    live = (id, Vec::new());
                }
                let room = (MAX_LIVE_FILES + 1).saturating_sub(live.1.len());
                live.1.extend(files.into_iter().take(room));
                if !more {
                    let files = std::mem::take(&mut live.1);
                    store.live_set_theirs(&contact, &id, &files)?;
                }
            }
            Frame::Done => return Ok(()),
        }
    }
}
