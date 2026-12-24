//! Applying local actions and remote events, plus retention.

use crate::avatar::validate_avatar;
use crate::emoji::{
    names_in, reaction_name, resolve, usable, valid_refs, EmojiHash, EmojiRef, MAX_EMOJI_REFS,
};
use crate::group;
use crate::model::{
    clean_file_name, is_own, now_ms, Attachment, Event, EventBody, Key, LinkPreview, Message,
    MessageStatus, MsgId, Profile, Snapshot, MAX_ATTACHMENTS, MAX_FILE, MAX_THUMB,
};
use crate::store::{Store, StoreError};

pub const MAX_BODY: usize = 4000;
pub const MAX_EMOJI: usize = 32;
/// Most distinct reactions a peer can put on one message.
pub const MAX_REACTIONS: usize = 20;
pub const MAX_NAME: usize = 32;
pub const RETAIN: usize = 1000;
pub const GRACE: i64 = 24 * 3600 * 1000;
/// A peer's timestamp, never later than my own clock: a wrong or hostile
/// clock can't sort messages above mine, push mine out of the 1000 kept, or
/// win every pin.
pub(crate) fn peer_ts(ts: i64) -> i64 {
    ts.clamp(0, now_ms())
}

/// The same for a pin. What I do next goes after it (`local_pin`), so it may be a little
/// ahead: their app compares with its own clock's time.
fn pin_ts(ts: i64) -> i64 {
    ts.clamp(0, now_ms().saturating_add(GRACE))
}

/// The message an outgoing event is about, if any.
fn about(body: &EventBody) -> Option<&MsgId> {
    match body {
        EventBody::Msg { id, .. }
        | EventBody::Edit { id, .. }
        | EventBody::Delete { id }
        | EventBody::React { id, .. }
        | EventBody::Pin { id, .. } => Some(id),
        EventBody::Move { game, .. } => Some(game),
        EventBody::Profile { .. } | EventBody::Group(_) => None,
    }
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum ApplyError {
    #[error("That message is too long or invalid.")]
    Invalid,
    #[error("You can only change your own messages.")]
    NotAllowed,
    #[error("That message no longer exists.")]
    NotFound,
    #[error("That emoji isn't available any more.")]
    NoEmoji,
    #[error("You're not in this group any more.")]
    NotInGroup,
    #[error("Only the person who made the group can do that.")]
    NotOwner,
    #[error("Give the group a name of up to 50 characters.")]
    BadGroupName,
    #[error("A group has 2 to 10 people, you included.")]
    GroupSize,
    #[error("You have too many groups. Leave one and delete it first.")]
    TooManyGroups,
    /// Not lost: whoever sent it keeps it, and tries again.
    #[error("You're not in that group yet.")]
    NotYet,
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// What changed after applying something.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Applied {
    /// Messages that arrived for the first time (the ones worth a notification).
    pub inserted: Vec<MsgId>,
    pub changed: Vec<MsgId>,
    pub removed: Vec<MsgId>,
    pub profile: bool,
    /// Groups whose name, people or my place in them changed.
    pub groups: Vec<Key>,
    /// Moves someone made in a game.
    pub moves: Vec<(MsgId, crate::game::Move)>,
    /// Something was queued for others in a group.
    pub passed_on: bool,
    /// The group whose chat it was in, if not the contact's.
    pub chat: Option<Key>,
}

impl Applied {
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty()
            && self.removed.is_empty()
            && !self.profile
            && self.groups.is_empty()
            && self.moves.is_empty()
    }
}

fn check_body(body: &str) -> Result<(), ApplyError> {
    if body.chars().count() > MAX_BODY {
        return Err(ApplyError::Invalid);
    }
    Ok(())
}

/// Checks a message's files and returns them with safe names. Ids must be new
/// (a peer can't take over an attachment that already exists here).
fn check_attachments(store: &Store, atts: &[Attachment]) -> Result<Vec<Attachment>, ApplyError> {
    if atts.len() > MAX_ATTACHMENTS {
        return Err(ApplyError::Invalid);
    }
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(atts.len());
    for a in atts {
        let mime_ok = !a.mime.is_empty()
            && a.mime.len() <= 100
            && a.mime.contains('/')
            && a.mime.bytes().all(|b| b.is_ascii_graphic());
        if a.size > MAX_FILE
            || a.thumb.as_ref().is_some_and(|t| t.len() > MAX_THUMB)
            || !mime_ok
            || !seen.insert(a.id)
            || store.attachment_owner(&a.id)?.is_some()
        {
            return Err(ApplyError::Invalid);
        }
        out.push(Attachment {
            name: clean_file_name(&a.name),
            mime: a.mime.to_ascii_lowercase(),
            ..a.clone()
        });
    }
    Ok(out)
}

fn check_preview(p: &Option<LinkPreview>) -> Result<(), ApplyError> {
    match p {
        Some(p) if !p.valid() => Err(ApplyError::Invalid),
        _ => Ok(()),
    }
}

fn check_emoji(emoji: &str) -> Result<(), ApplyError> {
    if emoji.is_empty() || emoji.len() > MAX_EMOJI {
        return Err(ApplyError::Invalid);
    }
    Ok(())
}

fn check_refs(refs: &[EmojiRef]) -> Result<(), ApplyError> {
    if valid_refs(refs) {
        Ok(())
    } else {
        Err(ApplyError::Invalid)
    }
}

/// Drops references that neither the text nor a reaction uses any more.
fn prune_emojis(m: &mut Message) {
    let refs = std::mem::take(&mut m.emojis);
    let in_text = names_in(&m.body, |n| refs.iter().any(|e| e.name == n));
    let keep = |e: &EmojiRef| {
        in_text.contains(&e.name.as_str())
            || m.reactions
                .iter()
                .map(|r| &r.0)
                .chain(m.others.iter().map(|r| &r.0))
                .any(|r| reaction_name(r) == Some(e.name.as_str()))
    };
    m.emojis = refs.iter().filter(|e| keep(e)).cloned().collect();
}

/// The references of an edited message: the new text's, plus those its reactions use.
fn set_text(m: &mut Message, body: &str, refs: Vec<EmojiRef>) {
    let old = std::mem::replace(&mut m.emojis, refs);
    for e in old {
        if !m.emojis.iter().any(|x| x.name == e.name) {
            m.emojis.push(e);
        }
    }
    m.body = body.to_string();
    prune_emojis(m);
}

/// Notes the picture behind a reaction. If the message already uses that name for
/// another picture, that one stays.
fn add_ref(m: &mut Message, name: &str, hash: EmojiHash) {
    if m.emojis.len() < MAX_EMOJI_REFS && !m.emojis.iter().any(|e| e.name == name) {
        m.emojis.push(EmojiRef {
            name: name.to_string(),
            hash,
        });
    }
}

fn own(store: &Store, id: &MsgId) -> Result<Message, ApplyError> {
    let m = store.message(id)?.ok_or(ApplyError::NotFound)?;
    if !m.from_me {
        return Err(ApplyError::NotAllowed);
    }
    Ok(m)
}

pub(crate) fn queue(store: &Store, contact: &Key, body: EventBody) -> Result<(), ApplyError> {
    let now = now_ms();
    post(store, contact, store.my_id(now), now, body)
}

/// Queues an event to the contact, or to everyone in the group.
fn post(
    store: &Store,
    chat: &Key,
    id: [u8; 16],
    ts: i64,
    body: EventBody,
) -> Result<(), ApplyError> {
    match store.group(chat)? {
        Some(g) => group::post_chat(store, &g, id, ts, body),
        None => Ok(store.enqueue(chat, &Event { id, ts, body })?),
    }
}

/// Stores a new outgoing message and queues it. The event id is the message id,
/// so the peer's ack marks the message delivered.
pub fn local_send(
    store: &Store,
    contact: &Key,
    body: &str,
    reply_to: Option<MsgId>,
    attachments: Vec<Attachment>,
) -> Result<Message, ApplyError> {
    local_send_trimmed(store, contact, body, reply_to, attachments, None).map(|(m, _)| m)
}

/// `local_send`, also giving the old messages it dropped to stay within the limit
/// (their files are no longer needed).
pub fn local_send_trimmed(
    store: &Store,
    contact: &Key,
    body: &str,
    reply_to: Option<MsgId>,
    attachments: Vec<Attachment>,
    preview: Option<LinkPreview>,
) -> Result<(Message, Vec<MsgId>), ApplyError> {
    check_body(body)?;
    if body.trim().is_empty() && attachments.is_empty() {
        return Err(ApplyError::Invalid);
    }
    let attachments = check_attachments(store, &attachments)?;
    let emojis = resolve(body, &[], &usable(store, contact)?);
    let now = now_ms();
    let id = store.my_id(now);
    let m = Message {
        id,
        contact: *contact,
        from_me: true,
        ts: store.time_to_keep(contact, now, now)?,
        body: body.to_string(),
        reply_to,
        edited: false,
        deleted: false,
        pinned: false,
        pin_ts: 0,
        grace_until: None,
        status: MessageStatus::Waiting,
        reactions: vec![],
        from: None,
        others: vec![],
        attachments,
        preview: preview.and_then(LinkPreview::trimmed),
        emojis,
    };
    store.atomically(|| {
        store.upsert_message(&m)?;
        post(
            store,
            contact,
            id,
            now,
            EventBody::Msg {
                id,
                body: m.body.clone(),
                reply_to,
                attachments: m.attachments.clone(),
                preview: m.preview.clone(),
                emojis: m.emojis.clone(),
            },
        )?;
        let removed = trim(store, contact, now, false)?;
        Ok((m, removed))
    })
}

pub fn local_edit(store: &Store, id: &MsgId, body: &str) -> Result<Message, ApplyError> {
    check_body(body)?;
    store.atomically(|| {
        let mut m = own(store, id)?;
        let refs = resolve(body, &m.emojis, &usable(store, &m.contact)?);
        set_text(&mut m, body, refs.clone());
        m.edited = true;
        store.upsert_message(&m)?;
        // Not sent yet: send the new text instead, so the old text never leaves.
        for mut ev in store.pending(&m.contact)? {
            match &mut ev.body {
                EventBody::Msg {
                    id: mid,
                    body: b,
                    emojis,
                    ..
                } if mid == id => {
                    *b = m.body.clone();
                    *emojis = refs.clone();
                    store.replace_pending(&m.contact, &ev)?;
                }
                EventBody::Edit { id: mid, .. } if mid == id => store.ack(&m.contact, &ev.id)?,
                _ => {}
            }
        }
        // Still sent, in case the original was already in flight.
        queue(
            store,
            &m.contact,
            EventBody::Edit {
                id: *id,
                body: m.body.clone(),
                emojis: refs,
            },
        )?;
        Ok(m)
    })
}

/// Deletes one of my messages everywhere. Removing it frees its retention slot.
pub fn local_delete(store: &Store, id: &MsgId) -> Result<Key, ApplyError> {
    store.atomically(|| {
        let m = own(store, id)?;
        store.delete_forever(id)?;
        // Anything about it that hasn't gone out yet never will.
        for ev in store.pending(&m.contact)? {
            if about(&ev.body) == Some(id) {
                store.ack(&m.contact, &ev.id)?;
            }
        }
        if let Some(g) = store.group(&m.contact)? {
            group::unsend(store, &g, id)?;
        }
        // Still sent, in case the message was already in flight.
        queue(store, &m.contact, EventBody::Delete { id: *id })?;
        Ok(m.contact)
    })
}

pub fn local_react(
    store: &Store,
    id: &MsgId,
    emoji: &str,
    on: bool,
) -> Result<Message, ApplyError> {
    check_emoji(emoji)?;
    store.atomically(|| {
        let mut m = store.message(id)?.ok_or(ApplyError::NotFound)?;
        let mut custom = None;
        if let Some(name) = reaction_name(emoji) {
            custom = resolve(emoji, &m.emojis, &usable(store, &m.contact)?)
                .first()
                .map(|e| e.hash);
            match custom {
                Some(hash) => add_ref(&mut m, name, hash),
                None if on => return Err(ApplyError::NoEmoji),
                None => {}
            }
        }
        set_reaction(&mut m, emoji, true, on);
        prune_emojis(&mut m);
        store.upsert_message(&m)?;
        queue(
            store,
            &m.contact,
            EventBody::React {
                id: *id,
                emoji: emoji.to_string(),
                on,
                custom,
            },
        )?;
        Ok(m)
    })
}

pub fn local_pin(store: &Store, id: &MsgId, pinned: bool) -> Result<Message, ApplyError> {
    store.atomically(|| local_pin_inner(store, id, pinned))
}

fn local_pin_inner(store: &Store, id: &MsgId, pinned: bool) -> Result<Message, ApplyError> {
    let mut m = store.message(id)?.ok_or(ApplyError::NotFound)?;
    // The other side only takes what's newer than what it has, and its clock may be ahead.
    let now = now_ms().max(pin_ts(m.pin_ts.saturating_add(1)));
    set_pin(&mut m, pinned, now);
    store.upsert_message(&m)?;
    let snapshot = pinned.then(|| Snapshot {
        from_sender: m.from_me,
        ts: m.ts,
        body: m.body.clone(),
        reply_to: m.reply_to,
        attachments: m.attachments.clone(),
        preview: m.preview.clone(),
        emojis: m.emojis.clone(),
    });
    post(
        store,
        &m.contact,
        store.my_id(now_ms()),
        now,
        EventBody::Pin {
            id: *id,
            pinned,
            snapshot,
        },
    )?;
    Ok(m)
}

/// Saves my profile and queues it to every contact.
pub fn set_my_profile_and_broadcast(store: &Store, profile: &Profile) -> Result<(), ApplyError> {
    let name = profile.name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(ApplyError::Invalid);
    }
    if let Some(a) = &profile.avatar {
        validate_avatar(a).map_err(|_| ApplyError::Invalid)?;
    }
    store.atomically(|| broadcast_profile(store, profile, name))
}

fn broadcast_profile(store: &Store, profile: &Profile, name: &str) -> Result<(), ApplyError> {
    store.set_my_profile(profile)?;
    for c in store.contacts()? {
        // Only the newest profile matters: drop any still-unsent older one.
        for old in store.pending(&c.key)? {
            if matches!(old.body, EventBody::Profile { .. }) {
                store.ack(&c.key, &old.id)?;
            }
        }
        queue(
            store,
            &c.key,
            EventBody::Profile {
                name: name.to_string(),
                avatar: profile.avatar.clone(),
            },
        )?;
    }
    group::broadcast_name(store, name)
}

pub fn mark_delivered(store: &Store, id: &MsgId) -> Result<Option<Message>, ApplyError> {
    // In one go, so an edit made meanwhile isn't undone.
    store.atomically(|| {
        let Some(mut m) = store.message(id)? else {
            return Ok(None);
        };
        if m.from_me && m.status != MessageStatus::Delivered {
            m.status = MessageStatus::Delivered;
            store.upsert_message(&m)?;
            return Ok(Some(m));
        }
        Ok(None)
    })
}

fn set_reaction(m: &mut Message, emoji: &str, by_me: bool, on: bool) {
    let entry = (emoji.to_string(), by_me);
    m.reactions.retain(|r| r != &entry);
    if on {
        m.reactions.push(entry);
    }
}

fn set_pin(m: &mut Message, pinned: bool, ts: i64) {
    m.pinned = pinned;
    m.pin_ts = ts;
    m.grace_until = if pinned {
        None
    } else {
        Some(ts.saturating_add(GRACE))
    };
}

/// Applies an event received from `contact`. Idempotent.
pub fn apply_remote(store: &Store, contact: &Key, ev: &Event) -> Result<Applied, ApplyError> {
    store.atomically(|| apply_remote_inner(store, contact, ev))
}

fn apply_remote_inner(store: &Store, contact: &Key, ev: &Event) -> Result<Applied, ApplyError> {
    if let EventBody::Group(signed) = &ev.body {
        return group::apply(store, contact, ev, signed);
    }
    if store.contact(contact)?.is_none() {
        return Ok(Applied::default());
    }
    apply_chat(store, contact, None, ev.ts, &ev.body)
}

/// Applies what someone else did in `chat`: the contact it belongs to, or, in a
/// group, the member `author`.
pub(crate) fn apply_chat(
    store: &Store,
    contact: &Key,
    author: Option<&Key>,
    ts: i64,
    body: &EventBody,
) -> Result<Applied, ApplyError> {
    let mut out = Applied::default();
    let (ts, pin_ts) = (peer_ts(ts), pin_ts(ts));
    let wrote = |m: &Message| !m.from_me && m.from.as_ref() == author;
    // The message, if it exists and belongs to this conversation.
    let theirs = |id: &MsgId| -> Result<Option<Message>, ApplyError> {
        Ok(store.message(id)?.filter(|m| m.contact == *contact))
    };
    // In a group an id says who made it. A message by anyone else that has the id, or
    // a file with the id, only got here first to keep the real one out.
    let impostor = |m: &Message| author.is_some() && !(wrote(m) && m.contact == *contact);
    match body {
        EventBody::Msg {
            id,
            body,
            reply_to,
            attachments,
            preview,
            emojis,
        } => {
            check_body(body)?;
            check_preview(preview)?;
            check_refs(emojis)?;
            if let Some(m) = store.message(id)? {
                if !impostor(&m) {
                    return Ok(out);
                }
                store.delete_message(id)?;
            }
            // Sent again because they didn't hear that it got here, and cleared since.
            // (A group's events are all known by their ids. This is theirs alone, so
            // nobody uses up the id of anyone else's.)
            if author.is_none() {
                let hash = blake3::hash(&[&contact[..], &id[..]].concat());
                let seen = hash.as_bytes()[..16].try_into().expect("16 bytes");
                if store.event_seen(&seen)? {
                    return Ok(out);
                }
                store.see_event(&seen)?;
            }
            for a in attachments.iter().filter(|_| author.is_some()) {
                if !author.is_some_and(|k| is_own(&a.id, k)) {
                    return Err(ApplyError::Invalid);
                }
                if let Some(owner) = store.attachment_owner(&a.id)? {
                    if store.message(&owner)?.is_some_and(|m| impostor(&m)) {
                        store.delete_message(&owner)?;
                    }
                }
            }
            let attachments = check_attachments(store, attachments)?;
            let now = now_ms();
            store.upsert_message(&Message {
                id: *id,
                contact: *contact,
                from_me: false,
                ts: store.time_to_keep(contact, ts, now)?,
                body: body.clone(),
                reply_to: *reply_to,
                edited: false,
                deleted: false,
                pinned: false,
                pin_ts: 0,
                grace_until: None,
                status: MessageStatus::Received,
                reactions: vec![],
                from: author.copied(),
                others: vec![],
                attachments,
                preview: preview.clone(),
                emojis: emojis.clone(),
            })?;
            out.inserted.push(*id);
            out.changed.push(*id);
            out.removed = trim(store, contact, now, false)?;
        }
        EventBody::Edit { id, body, emojis } => {
            check_body(body)?;
            check_refs(emojis)?;
            if let Some(mut m) = theirs(id)?.filter(wrote) {
                let before = m.clone();
                set_text(&mut m, body, emojis.clone());
                m.edited = true;
                if m != before {
                    store.upsert_message(&m)?;
                    out.changed.push(*id);
                }
            }
        }
        EventBody::Delete { id } => {
            if theirs(id)?.filter(wrote).is_some() {
                store.delete_forever(id)?;
                out.removed.push(*id);
            }
        }
        EventBody::React {
            id,
            emoji,
            on,
            custom,
        } => {
            check_emoji(emoji)?;
            if let Some(mut m) = theirs(id)? {
                let before = (m.reactions.clone(), m.others.clone());
                let (exists, theirs_count) = match author {
                    None => (
                        m.reactions.iter().any(|r| r.0 == *emoji && !r.1),
                        m.reactions.iter().filter(|r| !r.1).count(),
                    ),
                    Some(a) => (
                        m.others.iter().any(|r| r.0 == *emoji && r.1 == *a),
                        m.others.iter().filter(|r| r.1 == *a).count(),
                    ),
                };
                if *on && !exists && theirs_count >= MAX_REACTIONS {
                    return Ok(out);
                }
                if let (true, Some(name), Some(hash)) = (*on, reaction_name(emoji), custom) {
                    add_ref(&mut m, name, *hash);
                }
                match author {
                    None => set_reaction(&mut m, emoji, false, *on),
                    Some(a) if !*on => m.others.retain(|r| !(r.0 == *emoji && r.1 == *a)),
                    Some(a) if !exists => m.others.push((emoji.clone(), *a)),
                    Some(_) => {}
                }
                prune_emojis(&mut m);
                if (&m.reactions, &m.others) != (&before.0, &before.1) {
                    store.upsert_message(&m)?;
                    out.changed.push(*id);
                }
            }
        }
        EventBody::Pin {
            id,
            pinned,
            snapshot,
        } => match theirs(id)? {
            Some(mut m) => {
                if pin_ts > m.pin_ts {
                    set_pin(&mut m, *pinned, pin_ts);
                    store.upsert_message(&m)?;
                    out.changed.push(*id);
                }
            }
            None => {
                // A pin always wins: restore a message we already trimmed,
                // unless it was deleted on purpose. Only their own messages:
                // a peer's word is no proof that I wrote something.
                let gone_for_good = store.is_deleted_forever(id)?;
                if let (true, Some(snap), None, false) = (
                    *pinned,
                    snapshot.as_ref().filter(|s| s.from_sender),
                    store.message(id)?,
                    gone_for_good,
                ) {
                    check_body(&snap.body)?;
                    check_preview(&snap.preview)?;
                    check_refs(&snap.emojis)?;
                    let attachments = check_attachments(store, &snap.attachments)?;
                    store.upsert_message(&Message {
                        id: *id,
                        contact: *contact,
                        from_me: false,
                        ts: peer_ts(snap.ts),
                        body: snap.body.clone(),
                        reply_to: snap.reply_to,
                        edited: false,
                        deleted: false,
                        pinned: true,
                        pin_ts,
                        grace_until: None,
                        status: MessageStatus::Received,
                        reactions: vec![],
                        from: author.copied(),
                        others: vec![],
                        attachments,
                        preview: snap.preview.clone(),
                        emojis: snap.emojis.clone(),
                    })?;
                    out.changed.push(*id);
                }
            }
        },
        EventBody::Profile { name, avatar } => {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > MAX_NAME {
                return Err(ApplyError::Invalid);
            }
            // A bad picture is dropped; the name still applies.
            let avatar = avatar.clone().filter(|a| validate_avatar(a).is_ok());
            store.set_contact_profile(contact, Some(name.to_string()), avatar)?;
            out.profile = true;
        }
        EventBody::Move { game, n, data } => {
            let Some(m) = theirs(game)? else {
                return Ok(out);
            };
            let who = author.unwrap_or(contact);
            if let Some(mv) = crate::game::apply_move(store, &m, who, *n, data)? {
                if *n == 0 {
                    // Now it's a game.
                    out.changed.push(*game);
                }
                out.moves.push((*game, mv));
            }
        }
        EventBody::Group(_) => return Err(ApplyError::Invalid),
    }
    Ok(out)
}

/// Removes messages beyond the newest `RETAIN`, except pinned ones and ones with
/// files in them, which don't count. Recently unpinned
/// messages (with a grace period) are only removed by the daily trim, once
/// their grace has expired.
pub fn trim(store: &Store, contact: &Key, now: i64, daily: bool) -> Result<Vec<MsgId>, ApplyError> {
    let mut removed = vec![];
    for m in store.unpinned_newest_first(contact, RETAIN)? {
        let remove = match m.grace_until {
            Some(g) => daily && g <= now,
            None => true,
        };
        if remove {
            store.delete_message(&m.id)?;
            removed.push(m.id);
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::*;
    use crate::store::Store;

    const ME_PEER: Key = [2; 32];

    fn store() -> Store {
        let s = Store::open_in_memory(&[1; 32]).unwrap();
        s.add_contact(&Contact {
            key: ME_PEER,
            nickname: None,
            name: None,
            avatar: None,
            added_at: 0,
        })
        .unwrap();
        s
    }

    fn remote_msg(ts: i64, body: &str) -> Event {
        let id = new_id(ts);
        Event {
            id,
            ts,
            body: EventBody::Msg {
                id,
                body: body.into(),
                reply_to: None,
                attachments: vec![],
                preview: None,
                emojis: vec![],
            },
        }
    }

    fn ev(ts: i64, body: EventBody) -> Event {
        Event {
            id: new_id(ts),
            ts,
            body,
        }
    }

    #[test]
    fn remote_msg_inserted_once() {
        let s = store();
        let e = remote_msg(10, "hola");
        let first = apply_remote(&s, &ME_PEER, &e).unwrap();
        assert_eq!(first.changed.len(), 1);
        let again = apply_remote(&s, &ME_PEER, &e).unwrap();
        assert!(again.is_empty());
        let m = s.message(&first.changed[0]).unwrap().unwrap();
        assert!(!m.from_me);
        assert_eq!(m.status, MessageStatus::Received);
    }

    #[test]
    fn apply_rejects_foreign_edit() {
        let s = store();
        let mine = local_send(&s, &ME_PEER, "mine", None, vec![]).unwrap();
        let r = apply_remote(
            &s,
            &ME_PEER,
            &ev(
                20,
                EventBody::Edit {
                    id: mine.id,
                    body: "hacked".into(),
                    emojis: vec![],
                },
            ),
        )
        .unwrap();
        assert!(r.is_empty());
        assert_eq!(s.message(&mine.id).unwrap().unwrap().body, "mine");
        let r = apply_remote(&s, &ME_PEER, &ev(21, EventBody::Delete { id: mine.id })).unwrap();
        assert!(r.is_empty());
        assert!(s.message(&mine.id).unwrap().is_some());
    }

    #[test]
    fn unknown_contact_is_ignored() {
        let s = store();
        assert!(apply_remote(&s, &[9; 32], &remote_msg(1, "x"))
            .unwrap()
            .is_empty());
    }

    #[test]
    fn body_too_long_rejected() {
        let s = store();
        let long = "a".repeat(MAX_BODY + 1);
        assert!(matches!(
            apply_remote(&s, &ME_PEER, &remote_msg(1, &long)),
            Err(ApplyError::Invalid)
        ));
        assert!(matches!(
            local_send(&s, &ME_PEER, &long, None, vec![]),
            Err(ApplyError::Invalid)
        ));
    }

    #[test]
    fn huge_emoji_rejected() {
        let s = store();
        let r = apply_remote(&s, &ME_PEER, &remote_msg(1, "x")).unwrap();
        let big = "😀".repeat(20);
        let e = ev(
            2,
            EventBody::React {
                id: r.changed[0],
                emoji: big,
                on: true,
                custom: None,
            },
        );
        assert!(matches!(
            apply_remote(&s, &ME_PEER, &e),
            Err(ApplyError::Invalid)
        ));
    }

    #[test]
    fn remote_edit_delete_react() {
        let s = store();
        let id = apply_remote(&s, &ME_PEER, &remote_msg(1, "x"))
            .unwrap()
            .changed[0];
        apply_remote(
            &s,
            &ME_PEER,
            &ev(
                2,
                EventBody::Edit {
                    id,
                    body: "y".into(),
                    emojis: vec![],
                },
            ),
        )
        .unwrap();
        let m = s.message(&id).unwrap().unwrap();
        assert!(m.edited && m.body == "y");
        apply_remote(
            &s,
            &ME_PEER,
            &ev(
                3,
                EventBody::React {
                    id,
                    emoji: "❤️".into(),
                    on: true,
                    custom: None,
                },
            ),
        )
        .unwrap();
        assert_eq!(
            s.message(&id).unwrap().unwrap().reactions,
            vec![("❤️".to_string(), false)]
        );
        let r = apply_remote(&s, &ME_PEER, &ev(4, EventBody::Delete { id })).unwrap();
        assert_eq!(r.removed, vec![id]);
        assert!(s.message(&id).unwrap().is_none());
    }

    #[test]
    fn trim_keeps_1000_unpinned_plus_pins() {
        let s = store();
        let mut ids = vec![];
        for i in 0..1003 {
            ids.push(
                apply_remote(&s, &ME_PEER, &remote_msg(1000 + i, "m"))
                    .unwrap()
                    .changed[0],
            );
            if i < 2 {
                local_pin(&s, &ids[i as usize], true).unwrap();
            }
        }
        assert_eq!(s.count_unpinned(&ME_PEER).unwrap(), 1000);
        assert!(s.message(&ids[0]).unwrap().unwrap().pinned);
        assert!(s.message(&ids[1]).unwrap().unwrap().pinned);
        assert!(s.message(&ids[2]).unwrap().is_none());
    }

    #[test]
    fn a_message_dated_long_ago_isnt_lost() {
        let s = store();
        let later = now_ms() + 10_000;
        for i in 0..1000 {
            apply_remote(&s, &ME_PEER, &remote_msg(later + i, "m")).unwrap();
        }
        for mut m in s.messages(&ME_PEER, 1000, None).unwrap() {
            m.ts += 100_000; // My clock was ahead until now.
            s.upsert_message(&m).unwrap();
        }
        // Their clock is behind, or it was written before a long time offline.
        let old = remote_msg(1000, "from the plane");
        let r = apply_remote(&s, &ME_PEER, &old).unwrap();
        assert_eq!(r.inserted, [old.id]);
        assert_eq!(r.removed.len(), 1);
        assert!(!r.removed.contains(&old.id));
        let mine = local_send(&s, &ME_PEER, "my clock is behind", None, vec![]).unwrap();
        let shown = s.messages(&ME_PEER, 2, None).unwrap();
        let ids: Vec<_> = shown.iter().map(|m| m.id).collect();
        assert_eq!(ids, [old.id, mine.id]);
        assert_eq!(s.count_unpinned(&ME_PEER).unwrap(), 1000);
    }

    #[test]
    fn a_cleared_message_sent_again_isnt_new() {
        let s = store();
        // The connection dropped before they heard that it got here.
        let first = remote_msg(1000, "long ago");
        apply_remote(&s, &ME_PEER, &first).unwrap();
        for i in 0..1000 {
            apply_remote(&s, &ME_PEER, &remote_msg(2000 + i, "m")).unwrap();
        }
        assert_eq!(s.message(&first.id).unwrap(), None);
        assert!(apply_remote(&s, &ME_PEER, &first).unwrap().is_empty());
        assert_eq!(s.message(&first.id).unwrap(), None);
    }

    #[test]
    fn a_pin_from_a_wild_clock_settles() {
        let s = store();
        let mut m = local_send(&s, &ME_PEER, "here", None, vec![]).unwrap();
        // Pinned while my clock was a month ahead.
        set_pin(&mut m, true, now_ms() + 30 * GRACE);
        s.upsert_message(&m).unwrap();
        let mine = local_pin(&s, &m.id, true).unwrap().pin_ts;
        assert!(mine <= now_ms() + GRACE, "or they could never unpin it");
    }

    #[test]
    fn the_last_pin_wins_with_a_clock_behind() {
        let s = store();
        let m = local_send(&s, &ME_PEER, "here", None, vec![]).unwrap();
        let ahead = now_ms() + 60_000;
        let pin = EventBody::Pin {
            id: m.id,
            pinned: true,
            snapshot: None,
        };
        apply_remote(&s, &ME_PEER, &ev(ahead, pin)).unwrap();
        assert!(s.message(&m.id).unwrap().unwrap().pinned);
        local_pin(&s, &m.id, false).unwrap();
        // They only take what's newer than their own.
        let sent = s.pending(&ME_PEER).unwrap().pop().unwrap();
        assert!(sent.ts > ahead, "{} {ahead}", sent.ts);
    }

    #[test]
    fn files_are_never_cleared_and_dont_count() {
        let s = store();
        let gif = Attachment {
            mime: "image/gif".into(),
            ..att(4, 9)
        };
        let send = |body: &str, atts| {
            let m = local_send(&s, &ME_PEER, body, None, atts).unwrap();
            // Two in the same millisecond have no order.
            std::thread::sleep(std::time::Duration::from_millis(2));
            m.id
        };
        let photo = send("the lobby", vec![att(1, 5)]);
        // One file among GIFs is enough.
        let mixed = send("", vec![gif.clone(), att(2, 5)]);
        let only_gif = send("", vec![Attachment { id: [5; 16], ..gif }]);
        let got = remote_with(10, "", vec![att(3, 5)]);
        apply_remote(&s, &ME_PEER, &got).unwrap();
        assert_eq!(s.count_unpinned(&ME_PEER).unwrap(), 1);
        let later = now_ms() + 10_000;
        for i in 0..1001 {
            apply_remote(&s, &ME_PEER, &remote_msg(later + i, "m")).unwrap();
        }
        trim(&s, &ME_PEER, later + 2 * GRACE, true).unwrap();
        assert_eq!(s.count_unpinned(&ME_PEER).unwrap(), 1000);
        for id in [photo, mixed, got.id] {
            assert!(s.message(&id).unwrap().is_some());
        }
        assert!(s.message(&only_gif).unwrap().is_none());

        // And they can be listed by themselves, newest first.
        let ids = |l: Vec<Message>| l.iter().map(|m| m.id).collect::<Vec<_>>();
        let all = s.with_files(&ME_PEER, 10, None).unwrap();
        let (ts, first) = (all[0].ts, all[0].id);
        assert_eq!(ids(all), [mixed, photo, got.id]);
        let next = s.with_files(&ME_PEER, 1, Some((ts, first))).unwrap();
        assert_eq!(ids(next), [photo]);
        assert!(s.with_files(&[7; 32], 10, None).unwrap().is_empty());
        // Deleting still deletes.
        local_delete(&s, &photo).unwrap();
        assert_eq!(s.with_files(&ME_PEER, 10, None).unwrap().len(), 2);
    }

    #[test]
    fn delete_frees_slot() {
        let s = store();
        let mine = local_send(&s, &ME_PEER, "bye", None, vec![]).unwrap();
        for i in 0..999 {
            apply_remote(&s, &ME_PEER, &remote_msg(10_000 + i, "m")).unwrap();
        }
        let oldest_remote = s.messages(&ME_PEER, 1000, None).unwrap()[0].id;
        local_delete(&s, &mine.id).unwrap();
        apply_remote(&s, &ME_PEER, &remote_msg(50_000, "new")).unwrap();
        assert_eq!(s.count_unpinned(&ME_PEER).unwrap(), 1000);
        assert!(s.message(&oldest_remote).unwrap().is_some());
    }

    #[test]
    fn unpinned_old_message_survives_until_daily_trim() {
        let s = store();
        let first = apply_remote(&s, &ME_PEER, &remote_msg(1, "old"))
            .unwrap()
            .changed[0];
        local_pin(&s, &first, true).unwrap();
        for i in 0..1000 {
            apply_remote(&s, &ME_PEER, &remote_msg(100 + i, "m")).unwrap();
        }
        local_pin(&s, &first, false).unwrap();
        let now = now_ms();
        assert!(trim(&s, &ME_PEER, now, false).unwrap().is_empty());
        assert!(
            trim(&s, &ME_PEER, now, true).unwrap().is_empty(),
            "grace not expired yet"
        );
        let removed = trim(&s, &ME_PEER, now + GRACE + 1, true).unwrap();
        assert_eq!(removed, vec![first]);
    }

    #[test]
    fn pin_restores_trimmed_message_from_snapshot() {
        let s = store();
        let id = new_id(5);
        let snap = Snapshot {
            from_sender: true,
            ts: 5,
            body: "keep me".into(),
            reply_to: None,
            attachments: vec![],
            preview: None,
            emojis: vec![],
        };
        let r = apply_remote(
            &s,
            &ME_PEER,
            &ev(
                9,
                EventBody::Pin {
                    id,
                    pinned: true,
                    snapshot: Some(snap),
                },
            ),
        )
        .unwrap();
        assert_eq!(r.changed, vec![id]);
        let m = s.message(&id).unwrap().unwrap();
        assert!(m.pinned && !m.from_me && m.body == "keep me");
    }

    #[test]
    fn pin_last_writer_wins() {
        let s = store();
        let id = apply_remote(&s, &ME_PEER, &remote_msg(1, "x"))
            .unwrap()
            .changed[0];
        apply_remote(
            &s,
            &ME_PEER,
            &ev(
                50,
                EventBody::Pin {
                    id,
                    pinned: true,
                    snapshot: None,
                },
            ),
        )
        .unwrap();
        apply_remote(
            &s,
            &ME_PEER,
            &ev(
                40,
                EventBody::Pin {
                    id,
                    pinned: false,
                    snapshot: None,
                },
            ),
        )
        .unwrap();
        assert!(
            s.message(&id).unwrap().unwrap().pinned,
            "older unpin must not win"
        );
    }

    #[test]
    fn profile_event_updates_contact() {
        let s = store();
        let r = apply_remote(
            &s,
            &ME_PEER,
            &ev(
                1,
                EventBody::Profile {
                    name: "Sofía".into(),
                    avatar: None,
                },
            ),
        )
        .unwrap();
        assert!(r.profile);
        assert_eq!(
            s.contact(&ME_PEER).unwrap().unwrap().name.as_deref(),
            Some("Sofía")
        );
    }

    #[test]
    fn local_send_queues_event_with_message_id() {
        let s = store();
        let m = local_send(&s, &ME_PEER, "hi", None, vec![]).unwrap();
        let pending = s.pending(&ME_PEER).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, m.id);
        assert_eq!(m.status, MessageStatus::Waiting);
        mark_delivered(&s, &m.id).unwrap();
        assert_eq!(
            s.message(&m.id).unwrap().unwrap().status,
            MessageStatus::Delivered
        );
    }

    #[test]
    fn pin_does_not_resurrect_deleted_message() {
        let s = store();
        let m = local_send(&s, &ME_PEER, "oops", None, vec![]).unwrap();
        local_delete(&s, &m.id).unwrap();
        // Their pin crossed my delete in flight.
        let pin = ev(
            m.ts + 5,
            EventBody::Pin {
                id: m.id,
                pinned: true,
                snapshot: Some(Snapshot {
                    from_sender: false,
                    ts: m.ts,
                    body: "oops".into(),
                    reply_to: None,
                    attachments: vec![],
                    preview: None,
                    emojis: vec![],
                }),
            },
        );
        let out = apply_remote(&s, &ME_PEER, &pin).unwrap();
        assert!(out.is_empty());
        assert!(s.message(&m.id).unwrap().is_none());
    }

    #[test]
    fn huge_remote_ts_does_not_panic() {
        let s = store();
        let msg = remote_msg(10, "hi");
        apply_remote(&s, &ME_PEER, &msg).unwrap();
        let unpin = ev(
            i64::MAX,
            EventBody::Pin {
                id: msg.id,
                pinned: false,
                snapshot: None,
            },
        );
        apply_remote(&s, &ME_PEER, &unpin).unwrap();
        let m = s.message(&msg.id).unwrap().unwrap();
        assert!(m.grace_until.unwrap() > 0);
    }

    #[test]
    fn peer_reactions_are_capped() {
        let s = store();
        let msg = remote_msg(10, "hi");
        apply_remote(&s, &ME_PEER, &msg).unwrap();
        for i in 0..30u32 {
            let emoji = char::from_u32(0x1F600 + i).unwrap().to_string();
            let r = ev(
                20 + i as i64,
                EventBody::React {
                    id: msg.id,
                    emoji,
                    on: true,
                    custom: None,
                },
            );
            apply_remote(&s, &ME_PEER, &r).unwrap();
        }
        let m = s.message(&msg.id).unwrap().unwrap();
        assert_eq!(m.reactions.len(), MAX_REACTIONS);
        // Removing still works at the cap.
        let off = ev(
            99,
            EventBody::React {
                id: msg.id,
                emoji: "😀".into(),
                on: false,
                custom: None,
            },
        );
        apply_remote(&s, &ME_PEER, &off).unwrap();
        assert_eq!(
            s.message(&msg.id).unwrap().unwrap().reactions.len(),
            MAX_REACTIONS - 1
        );
    }

    #[test]
    fn new_messages_are_reported_as_inserted() {
        let s = store();
        let msg = remote_msg(10, "hi");
        assert_eq!(
            apply_remote(&s, &ME_PEER, &msg).unwrap().inserted,
            vec![msg.id]
        );
        assert!(apply_remote(&s, &ME_PEER, &msg)
            .unwrap()
            .inserted
            .is_empty());
        let r = ev(
            20,
            EventBody::React {
                id: msg.id,
                emoji: "👍".into(),
                on: true,
                custom: None,
            },
        );
        let out = apply_remote(&s, &ME_PEER, &r).unwrap();
        assert!(out.inserted.is_empty());
        assert_eq!(out.changed, vec![msg.id]);
    }

    #[test]
    fn newer_profile_replaces_queued_one() {
        let s = store();
        for name in ["A", "B", "C"] {
            set_my_profile_and_broadcast(
                &s,
                &Profile {
                    name: name.into(),
                    avatar: None,
                },
            )
            .unwrap();
        }
        let profiles: Vec<_> = s
            .pending(&ME_PEER)
            .unwrap()
            .into_iter()
            .filter_map(|e| match e.body {
                EventBody::Profile { name, .. } => Some(name),
                _ => None,
            })
            .collect();
        assert_eq!(profiles, vec!["C".to_string()]);
    }

    #[test]
    fn peer_cannot_plant_a_message_as_mine() {
        let s = store();
        let now = now_ms();
        let forged = ev(
            now,
            EventBody::Pin {
                id: new_id(now - 5),
                pinned: true,
                snapshot: Some(Snapshot {
                    from_sender: false,
                    ts: now - 5,
                    body: "I owe you $500".into(),
                    reply_to: None,
                    attachments: vec![],
                    preview: None,
                    emojis: vec![],
                }),
            },
        );
        let out = apply_remote(&s, &ME_PEER, &forged).unwrap();
        assert!(out.is_empty());
        assert!(s.messages(&ME_PEER, 50, None).unwrap().is_empty());
    }

    #[test]
    fn peer_pin_still_restores_their_own_trimmed_message() {
        let s = store();
        let now = now_ms();
        let id = new_id(now - 5);
        let pin = ev(
            now,
            EventBody::Pin {
                id,
                pinned: true,
                snapshot: Some(Snapshot {
                    from_sender: true,
                    ts: now - 5,
                    body: "remember this".into(),
                    reply_to: None,
                    attachments: vec![],
                    preview: None,
                    emojis: vec![],
                }),
            },
        );
        apply_remote(&s, &ME_PEER, &pin).unwrap();
        let m = s.message(&id).unwrap().unwrap();
        assert!(!m.from_me && m.pinned);
    }

    #[test]
    fn future_timestamps_from_peer_are_clamped() {
        let s = store();
        let far = i64::MAX - 1;
        for i in 0..10 {
            let id = new_id(i);
            let e = Event {
                id,
                ts: far - i,
                body: EventBody::Msg {
                    id,
                    body: format!("spam {i}"),
                    reply_to: None,
                    attachments: vec![],
                    preview: None,
                    emojis: vec![],
                },
            };
            apply_remote(&s, &ME_PEER, &e).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(3));
        let mine = local_send(&s, &ME_PEER, "newest", None, vec![]).unwrap();
        // Mine sorts last, and nothing the peer sent is dated in the future.
        let newest = s.messages(&ME_PEER, 11, None).unwrap();
        assert_eq!(newest.last().unwrap().id, mine.id);
        assert!(newest.iter().all(|m| m.ts <= now_ms()));
    }

    #[test]
    fn deleting_an_unsent_message_never_sends_it() {
        let s = store();
        let m = local_send(&s, &ME_PEER, "secret", None, vec![]).unwrap();
        local_react(&s, &m.id, "👍", true).unwrap();
        local_delete(&s, &m.id).unwrap();
        // Only the delete goes out, in case the message was already in flight.
        let pending = s.pending(&ME_PEER).unwrap();
        assert_eq!(pending.len(), 1);
        assert!(matches!(pending[0].body, EventBody::Delete { .. }));
    }

    #[test]
    fn editing_an_unsent_message_sends_only_the_new_text() {
        let s = store();
        let m = local_send(&s, &ME_PEER, "draft", None, vec![]).unwrap();
        local_edit(&s, &m.id, "final").unwrap();
        // The queued message carries the new text; the old text never leaves.
        let pending = s.pending(&ME_PEER).unwrap();
        match &pending[0].body {
            EventBody::Msg { body, .. } => assert_eq!(body, "final"),
            other => panic!("expected the message itself, got {other:?}"),
        }
        let json = serde_json::to_string(&pending).unwrap();
        assert!(!json.contains("draft"));
    }

    #[test]
    fn my_reactions_dont_use_up_the_peers_cap() {
        let s = store();
        let msg = remote_msg(10, "hi");
        apply_remote(&s, &ME_PEER, &msg).unwrap();
        for i in 0..MAX_REACTIONS as u32 {
            let emoji = char::from_u32(0x1F600 + i).unwrap().to_string();
            local_react(&s, &msg.id, &emoji, true).unwrap();
        }
        let theirs = ev(
            99,
            EventBody::React {
                id: msg.id,
                emoji: "🎉".into(),
                on: true,
                custom: None,
            },
        );
        let out = apply_remote(&s, &ME_PEER, &theirs).unwrap();
        assert_eq!(out.changed, vec![msg.id]);
    }

    // ---- Attachments ----

    fn att(b: u8, size: u64) -> Attachment {
        Attachment {
            id: [b; 16],
            name: format!("photo {b}.jpg"),
            mime: "image/jpeg".into(),
            size,
            hash: [b; 32],
            thumb: Some(vec![1, 2, 3]),
            width: Some(640),
            height: Some(480),
            duration_ms: None,
        }
    }

    fn remote_with(ts: i64, body: &str, atts: Vec<Attachment>) -> Event {
        let id = new_id(ts);
        Event {
            id,
            ts,
            body: EventBody::Msg {
                id,
                body: body.into(),
                reply_to: None,
                attachments: atts,
                preview: None,
                emojis: vec![],
            },
        }
    }

    #[test]
    fn msg_with_attachments_roundtrips_and_queues_fetch() {
        let s = store();
        let e = remote_with(10, "look", vec![att(1, 5), att(2, 0)]);
        let EventBody::Msg { id, .. } = e.body else {
            unreachable!()
        };
        apply_remote(&s, &ME_PEER, &e).unwrap();
        let m = s.message(&id).unwrap().unwrap();
        assert_eq!(m.attachments.len(), 2);
        assert_eq!(m.attachments[0].thumb, Some(vec![1, 2, 3]));
        assert_eq!(
            s.fetch_queue(&ME_PEER).unwrap(),
            vec![(id, [1; 16]), (id, [2; 16])]
        );
        assert_eq!(s.att_state(&[1; 16]).unwrap(), Some(AttState::Fetching));
        assert!(s.set_att_state(&[1; 16], AttState::Done).unwrap());
        assert_eq!(s.fetch_queue(&ME_PEER).unwrap(), vec![(id, [2; 16])]);

        // Mine are local and never fetched; sending queues them in the event.
        let mine = local_send(&s, &ME_PEER, "", None, vec![att(3, 9)]).unwrap();
        assert_eq!(s.att_state(&[3; 16]).unwrap(), Some(AttState::Local));
        let pending = s.pending(&ME_PEER).unwrap();
        let EventBody::Msg { attachments, .. } = &pending.last().unwrap().body else {
            panic!("expected the message")
        };
        assert_eq!(attachments, &mine.attachments);

        // Deleting the message takes its attachment rows along.
        local_delete(&s, &mine.id).unwrap();
        assert_eq!(s.att_state(&[3; 16]).unwrap(), None);
        assert!(!s.attachment_ids().unwrap().contains(&[3; 16]));
        assert!(s.attachment_ids().unwrap().contains(&[1; 16]));
    }

    #[test]
    fn remote_attachments_validated() {
        let s = store();
        let bad: Vec<Vec<Attachment>> = vec![
            (0..11).map(|i| att(i, 1)).collect(),
            vec![att(1, MAX_FILE + 1)],
            vec![Attachment {
                thumb: Some(vec![0; MAX_THUMB + 1]),
                ..att(1, 1)
            }],
            vec![Attachment {
                mime: "image jpeg".into(),
                ..att(1, 1)
            }],
            vec![att(1, 1), att(1, 2)],
        ];
        for (i, atts) in bad.into_iter().enumerate() {
            let e = remote_with(10 + i as i64, "x", atts);
            assert_eq!(
                apply_remote(&s, &ME_PEER, &e),
                Err(ApplyError::Invalid),
                "case {i}"
            );
        }
        // A peer can't reuse an attachment id that's already here (e.g. one of mine).
        local_send(&s, &ME_PEER, "mine", None, vec![att(7, 1)]).unwrap();
        let steal = remote_with(30, "x", vec![att(7, 1)]);
        assert_eq!(apply_remote(&s, &ME_PEER, &steal), Err(ApplyError::Invalid));
        assert_eq!(s.att_state(&[7; 16]).unwrap(), Some(AttState::Local));

        // Names are made safe rather than refused.
        let named = Attachment {
            name: "../../etc/pa\u{7}sswd\\x".into(),
            mime: "Image/PNG".into(),
            ..att(8, 1)
        };
        let e = remote_with(
            40,
            "",
            vec![
                named,
                Attachment {
                    name: "  ".into(),
                    ..att(9, 1)
                },
            ],
        );
        let EventBody::Msg { id, .. } = e.body else {
            unreachable!()
        };
        apply_remote(&s, &ME_PEER, &e).unwrap();
        let m = s.message(&id).unwrap().unwrap();
        assert_eq!(m.attachments[0].name, ".._.._etc_passwd_x");
        assert_eq!(m.attachments[0].mime, "image/png");
        assert_eq!(m.attachments[1].name, "file");
        assert_eq!(
            clean_file_name(&"é".repeat(300)).chars().count(),
            MAX_FILE_NAME
        );
    }

    #[test]
    fn caption_optional_with_attachments() {
        let s = store();
        assert!(local_send(&s, &ME_PEER, "  ", None, vec![]).is_err());
        assert!(local_send(&s, &ME_PEER, "", None, vec![att(1, 1)]).is_ok());
        assert!(local_send(
            &s,
            &ME_PEER,
            "",
            None,
            (20..31).map(|i| att(i, 1)).collect()
        )
        .is_err());
    }

    #[test]
    fn pin_restore_keeps_attachments() {
        let s = store();
        let id = new_id(5);
        let pin = ev(
            now_ms(),
            EventBody::Pin {
                id,
                pinned: true,
                snapshot: Some(Snapshot {
                    from_sender: true,
                    ts: 5,
                    body: "".into(),
                    reply_to: None,
                    attachments: vec![att(4, 10)],
                    preview: None,
                    emojis: vec![],
                }),
            },
        );
        apply_remote(&s, &ME_PEER, &pin).unwrap();
        let m = s.message(&id).unwrap().unwrap();
        assert_eq!(m.attachments, vec![att(4, 10)]);
        assert_eq!(s.fetch_queue(&ME_PEER).unwrap(), vec![(id, [4; 16])]);

        // My own pin carries the files in its snapshot.
        let mine = local_send(&s, &ME_PEER, "", None, vec![att(5, 1)]).unwrap();
        local_pin(&s, &mine.id, true).unwrap();
        let pending = s.pending(&ME_PEER).unwrap();
        let EventBody::Pin {
            snapshot: Some(snap),
            ..
        } = &pending.last().unwrap().body
        else {
            panic!("expected the pin")
        };
        assert_eq!(snap.attachments, mine.attachments);
    }

    #[test]
    fn old_event_without_attachments_still_parses() {
        let id = [3u8; 16];
        let json = format!(
            r#"{{"id":{id:?},"ts":1,"body":{{"Msg":{{"id":{id:?},"body":"hi","reply_to":null}}}}}}"#
        );
        let e: Event = serde_json::from_str(&json).unwrap();
        assert!(matches!(e.body, EventBody::Msg { ref attachments, .. } if attachments.is_empty()));
        let m = r#"{"id":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1],"contact":[2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2],"from_me":true,"ts":1,"body":"x","reply_to":null,"edited":false,"deleted":false,"pinned":false,"pin_ts":0,"grace_until":null,"status":"waiting","reactions":[]}"#;
        let m: Message = serde_json::from_str(m).unwrap();
        assert!(m.attachments.is_empty());
    }

    #[test]
    fn preview_for_media() {
        let s = store();
        let photo = local_send(&s, &ME_PEER, "", None, vec![att(1, 1)]).unwrap();
        assert_eq!(preview(&photo), "📷 Photo");
        let video = Attachment {
            mime: "video/mp4".into(),
            ..att(2, 1)
        };
        let doc = Attachment {
            mime: "application/pdf".into(),
            name: "plan.pdf".into(),
            ..att(3, 1)
        };
        let both = local_send(&s, &ME_PEER, "", None, vec![video, att(4, 1)]).unwrap();
        assert_eq!(preview(&both), "🎬 Video +1");
        let file = local_send(&s, &ME_PEER, "", None, vec![doc]).unwrap();
        assert_eq!(preview(&file), "📎 plan.pdf");
        let captioned = local_send(&s, &ME_PEER, "look!", None, vec![att(5, 1)]).unwrap();
        assert_eq!(preview(&captioned), "look!");
    }

    // ---- Link previews ------------------------------------------------------

    const JPEG: [u8; 4] = [0xFF, 0xD8, 0xFF, 0xE0];

    fn card() -> LinkPreview {
        LinkPreview {
            url: "https://example.com/a".into(),
            title: "A page".into(),
            description: "About it".into(),
            site: "Example".into(),
            image: Some(JPEG.to_vec()),
            width: Some(10),
            height: Some(5),
        }
    }

    fn remote_preview(ts: i64, p: LinkPreview) -> Event {
        let id = new_id(ts);
        Event {
            id,
            ts,
            body: EventBody::Msg {
                id,
                body: "see https://example.com/a".into(),
                reply_to: None,
                attachments: vec![],
                preview: Some(p),
                emojis: vec![],
            },
        }
    }

    #[test]
    fn remote_msg_keeps_its_preview() {
        let s = store();
        let e = remote_preview(10, card());
        apply_remote(&s, &ME_PEER, &e).unwrap();
        let m = s.message(&e.id).unwrap().unwrap();
        assert_eq!(m.preview, Some(card()));
    }

    #[test]
    fn remote_preview_with_long_title_is_refused() {
        let s = store();
        let p = LinkPreview {
            title: "x".repeat(MAX_PREVIEW_TITLE + 1),
            ..card()
        };
        assert_eq!(
            apply_remote(&s, &ME_PEER, &remote_preview(10, p)),
            Err(ApplyError::Invalid)
        );
        let p = LinkPreview {
            description: "x".repeat(MAX_PREVIEW_DESC + 1),
            ..card()
        };
        assert_eq!(
            apply_remote(&s, &ME_PEER, &remote_preview(11, p)),
            Err(ApplyError::Invalid)
        );
        let p = LinkPreview {
            site: "x".repeat(MAX_PREVIEW_SITE + 1),
            ..card()
        };
        assert_eq!(
            apply_remote(&s, &ME_PEER, &remote_preview(12, p)),
            Err(ApplyError::Invalid)
        );
    }

    #[test]
    fn remote_preview_with_non_image_is_refused() {
        let s = store();
        for (i, image) in [b"<svg/>".to_vec(), {
            let mut big = JPEG.to_vec();
            big.resize(MAX_THUMB + 1, 0);
            big
        }]
        .into_iter()
        .enumerate()
        {
            let p = LinkPreview {
                image: Some(image),
                ..card()
            };
            assert_eq!(
                apply_remote(&s, &ME_PEER, &remote_preview(10 + i as i64, p)),
                Err(ApplyError::Invalid),
                "case {i}"
            );
        }
    }

    #[test]
    fn remote_preview_with_file_url_is_refused() {
        let s = store();
        for (i, url) in [
            "file:///etc/passwd".to_string(),
            "javascript:alert(1)".into(),
            format!("https://e.com/{}", "a".repeat(MAX_PREVIEW_URL)),
        ]
        .into_iter()
        .enumerate()
        {
            let p = LinkPreview { url, ..card() };
            assert_eq!(
                apply_remote(&s, &ME_PEER, &remote_preview(10 + i as i64, p)),
                Err(ApplyError::Invalid),
                "case {i}"
            );
        }
    }

    #[test]
    fn old_msg_without_preview_still_parses() {
        let json = r#"{"Msg":{"id":[1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16],"body":"hi","reply_to":null}}"#;
        let body: EventBody = serde_json::from_str(json).unwrap();
        let EventBody::Msg { preview, .. } = body else {
            panic!("expected a message")
        };
        assert_eq!(preview, None);
    }

    #[test]
    fn local_send_keeps_preview() {
        let s = store();
        let (m, _) =
            local_send_trimmed(&s, &ME_PEER, "see it", None, vec![], Some(card())).unwrap();
        assert_eq!(m.preview, Some(card()));
        let pending = s.pending(&ME_PEER).unwrap();
        let EventBody::Msg { preview, .. } = &pending.last().unwrap().body else {
            panic!("expected the message")
        };
        assert_eq!(preview, &Some(card()));
    }

    #[test]
    fn local_send_trims_long_preview_text() {
        let s = store();
        let p = LinkPreview {
            title: "t".repeat(MAX_PREVIEW_TITLE + 50),
            image: Some(b"not an image".to_vec()),
            ..card()
        };
        let (m, _) = local_send_trimmed(&s, &ME_PEER, "x", None, vec![], Some(p)).unwrap();
        let got = m.preview.unwrap();
        assert_eq!(got.title.chars().count(), MAX_PREVIEW_TITLE);
        assert_eq!(got.image, None);
        let bad = LinkPreview {
            url: "ftp://x".into(),
            ..card()
        };
        let (m, _) = local_send_trimmed(&s, &ME_PEER, "y", None, vec![], Some(bad)).unwrap();
        assert_eq!(m.preview, None);
    }

    #[test]
    fn pin_snapshot_carries_preview() {
        let s = store();
        let (m, _) = local_send_trimmed(&s, &ME_PEER, "see", None, vec![], Some(card())).unwrap();
        local_pin(&s, &m.id, true).unwrap();
        let pending = s.pending(&ME_PEER).unwrap();
        let EventBody::Pin {
            snapshot: Some(snap),
            ..
        } = &pending.last().unwrap().body
        else {
            panic!("expected a pin with a snapshot")
        };
        assert_eq!(snap.preview, Some(card()));
    }

    // ---- Custom emoji ----

    use crate::emoji::{hash_of, tests::png};

    fn cat() -> Vec<u8> {
        png(8, 8, 1)
    }

    fn r(name: &str, data: &[u8]) -> EmojiRef {
        EmojiRef {
            name: name.into(),
            hash: hash_of(data),
        }
    }

    fn react(id: MsgId, emoji: &str, on: bool, custom: Option<EmojiHash>) -> Event {
        ev(
            20,
            EventBody::React {
                id,
                emoji: emoji.into(),
                on,
                custom,
            },
        )
    }

    #[test]
    fn sent_message_carries_its_emojis() {
        let s = store();
        s.add_my_emoji("cat", &cat(), 1).unwrap();
        s.set_contact_emojis(&ME_PEER, &[r("cat", b"theirs")])
            .unwrap();
        let m = local_send(&s, &ME_PEER, "hi :cat: :cat~2: :nope:", None, vec![]).unwrap();
        let want = vec![r("cat", &cat()), r("cat~2", b"theirs")];
        assert_eq!(m.emojis, want);
        match &s.pending(&ME_PEER).unwrap()[0].body {
            EventBody::Msg { emojis, .. } => assert_eq!(*emojis, want),
            b => panic!("{b:?}"),
        }
    }

    #[test]
    fn edit_keeps_the_picture_it_was_sent_with() {
        let s = store();
        s.add_my_emoji("cat", &cat(), 1).unwrap();
        let m = local_send(&s, &ME_PEER, ":cat:", None, vec![]).unwrap();
        s.remove_my_emoji("cat").unwrap();
        s.add_my_emoji("cat", b"another", 1).unwrap();
        s.add_my_emoji("dog", b"dog", 1).unwrap();
        let m = local_edit(&s, &m.id, ":dog: :cat:").unwrap();
        assert_eq!(m.emojis, [r("dog", b"dog"), r("cat", &cat())]);
        // Both the unsent message and the edit carry them.
        for e in s.pending(&ME_PEER).unwrap() {
            match e.body {
                EventBody::Msg { emojis, .. } | EventBody::Edit { emojis, .. } => {
                    assert_eq!(emojis, m.emojis)
                }
                b => panic!("{b:?}"),
            }
        }
        let m = local_edit(&s, &m.id, "none now").unwrap();
        assert!(m.emojis.is_empty());
    }

    #[test]
    fn custom_reaction_carries_and_drops_its_picture() {
        let s = store();
        s.add_my_emoji("cat", &cat(), 1).unwrap();
        let m = local_send(&s, &ME_PEER, "hi", None, vec![]).unwrap();
        let m = local_react(&s, &m.id, ":cat:", true).unwrap();
        assert_eq!(m.emojis, [r("cat", &cat())]);
        match &s.pending(&ME_PEER).unwrap().last().unwrap().body {
            EventBody::React { custom, .. } => assert_eq!(*custom, Some(hash_of(&cat()))),
            b => panic!("{b:?}"),
        }
        // Gone from my list: it can still be taken off, but not put on elsewhere.
        s.remove_my_emoji("cat").unwrap();
        let m = local_react(&s, &m.id, ":cat:", false).unwrap();
        assert!(m.emojis.is_empty() && m.reactions.is_empty());
        assert_eq!(
            local_react(&s, &m.id, ":cat:", true).unwrap_err(),
            ApplyError::NoEmoji
        );
    }

    #[test]
    fn remote_emojis_are_kept_and_checked() {
        let s = store();
        let mut e = remote_msg(10, ":cat:");
        if let EventBody::Msg { emojis, .. } = &mut e.body {
            *emojis = vec![r("cat", &cat())];
        }
        let id = apply_remote(&s, &ME_PEER, &e).unwrap().changed[0];
        assert_eq!(s.message(&id).unwrap().unwrap().emojis, [r("cat", &cat())]);
        // An edit replaces them; a reaction's picture outlives the edit.
        apply_remote(&s, &ME_PEER, &react(id, ":owl:", true, Some([7; 32]))).unwrap();
        let edit = |body: &str, emojis| {
            ev(
                30,
                EventBody::Edit {
                    id,
                    body: body.into(),
                    emojis,
                },
            )
        };
        apply_remote(&s, &ME_PEER, &edit(":dog:", vec![r("dog", b"d")])).unwrap();
        let names: Vec<_> = s
            .message(&id)
            .unwrap()
            .unwrap()
            .emojis
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["dog", "owl"]);
        let bad = vec![r("<img>", b"x")];
        assert!(apply_remote(&s, &ME_PEER, &edit("x", bad.clone())).is_err());
        let mut e = remote_msg(11, "x");
        if let EventBody::Msg { emojis, .. } = &mut e.body {
            *emojis = bad;
        }
        assert!(apply_remote(&s, &ME_PEER, &e).is_err());
    }

    /// Saving an edited message unchanged, after adding an emoji it names.
    #[test]
    fn a_second_edit_with_the_same_text_still_brings_its_pictures() {
        let s = store();
        let id = apply_remote(&s, &ME_PEER, &remote_msg(10, "hi"))
            .unwrap()
            .changed[0];
        let edit = |emojis| {
            let body = "go :dog:".into();
            ev(30, EventBody::Edit { id, body, emojis })
        };
        apply_remote(&s, &ME_PEER, &edit(vec![])).unwrap();
        let again = edit(vec![r("dog", b"d")]);
        assert_eq!(apply_remote(&s, &ME_PEER, &again).unwrap().changed, [id]);
        assert_eq!(s.message(&id).unwrap().unwrap().emojis, [r("dog", b"d")]);
        assert!(apply_remote(&s, &ME_PEER, &again)
            .unwrap()
            .changed
            .is_empty());
    }

    #[test]
    fn a_reaction_cant_change_a_picture_already_in_the_message() {
        let s = store();
        s.add_my_emoji("cat", &cat(), 1).unwrap();
        let m = local_send(&s, &ME_PEER, ":cat:", None, vec![]).unwrap();
        apply_remote(&s, &ME_PEER, &react(m.id, ":cat:", true, Some([9; 32]))).unwrap();
        let m = s.message(&m.id).unwrap().unwrap();
        assert_eq!(m.reactions, [(":cat:".to_string(), false)]);
        assert_eq!(m.emojis, [r("cat", &cat())]);
    }

    #[test]
    fn toggling_reactions_leaves_no_references_behind() {
        let s = store();
        let m = local_send(&s, &ME_PEER, "hi", None, vec![]).unwrap();
        for i in 0..100u8 {
            let e = format!(":e{i:03}:");
            for on in [true, false] {
                apply_remote(&s, &ME_PEER, &react(m.id, &e, on, Some([i; 32]))).unwrap();
            }
        }
        assert!(s.message(&m.id).unwrap().unwrap().emojis.is_empty());
    }

    #[test]
    fn pin_snapshot_carries_emojis() {
        let s = store();
        s.add_my_emoji("cat", &cat(), 1).unwrap();
        let m = local_send(&s, &ME_PEER, ":cat:", None, vec![]).unwrap();
        local_pin(&s, &m.id, true).unwrap();
        let pin = s.pending(&ME_PEER).unwrap().pop().unwrap();
        // On the other side, which had already let the message go.
        let other = store();
        apply_remote(&other, &ME_PEER, &pin).unwrap();
        assert_eq!(other.message(&m.id).unwrap().unwrap().emojis, m.emojis);
        // Checked like any other message.
        let mut bad = pin.clone();
        if let EventBody::Pin {
            snapshot: Some(s), ..
        } = &mut bad.body
        {
            s.emojis = vec![r("<img>", b"x")];
        }
        assert!(apply_remote(&store(), &ME_PEER, &bad).is_err());
    }

    #[test]
    fn events_from_before_custom_emoji_still_parse() {
        let id = [1u8; 16];
        let old = serde_json::json!({"Edit": {"id": id, "body": "x"}});
        assert!(matches!(
            serde_json::from_value::<EventBody>(old).unwrap(),
            EventBody::Edit { emojis, .. } if emojis.is_empty()
        ));
        let old = serde_json::json!({"React": {"id": id, "emoji": "x", "on": true}});
        assert!(matches!(
            serde_json::from_value::<EventBody>(old).unwrap(),
            EventBody::React { custom: None, .. }
        ));
    }
}
