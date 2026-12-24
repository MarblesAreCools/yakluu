//! Group chats. A group's id stands where a contact's key would, so its messages
//! are stored, trimmed, pinned and counted like any other chat's.
//!
//! Every event is signed by its author. Whoever gets one for the first time queues
//! it, unchanged, to the other members, so it gets around even if its author is off.
//! Queues keep their order, so an event always comes after the ones it builds on.

use std::collections::HashSet;

use iroh::{PublicKey, SecretKey, Signature};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::apply::{apply_chat, mark_delivered, Applied, ApplyError, MAX_NAME};
use crate::model::{is_own, new_id, now_ms, own, Event, EventBody, Key, MsgId};
use crate::store::{io, Store, StoreError};

pub type GroupId = Key;

/// Me included.
pub const MAX_MEMBERS: usize = 10;
pub const MAX_GROUPS: usize = 50;
/// Characters in a group's name.
pub const MAX_GROUP_NAME: usize = 50;
/// People who left, kept so their messages still show a name.
const MAX_PAST: usize = 50;
/// Events remembered, so a copy that comes late isn't applied again.
const SEEN_KEPT: i64 = 100_000;
/// What others said that waits here for someone who's off. Only a backup: whoever
/// said it keeps it for them too.
const MAX_PASSED: i64 = if cfg!(test) { 20 } else { 5000 };
const MAX_PASSED_BYTES: i64 = 50_000_000;
/// Says what's being signed: the same key also signs connections.
const SIGNING: &[u8] = b"yakluu group event 1\n";

pub(crate) const SCHEMA_V8: &str = "
CREATE TABLE IF NOT EXISTS groups (id BLOB PRIMARY KEY, json TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS group_seen (
    seq INTEGER PRIMARY KEY AUTOINCREMENT, id BLOB NOT NULL UNIQUE);
CREATE TABLE IF NOT EXISTS group_passed (
    seq INTEGER PRIMARY KEY, contact BLOB NOT NULL, size INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS group_passed_by_contact ON group_passed(contact);
CREATE TRIGGER IF NOT EXISTS group_passed_follows_outbox AFTER DELETE ON outbox
    BEGIN DELETE FROM group_passed WHERE seq = old.seq; END;
CREATE TABLE IF NOT EXISTS group_deletes (
    msg BLOB NOT NULL, author BLOB NOT NULL, PRIMARY KEY (msg, author));
CREATE INDEX IF NOT EXISTS outbox_by_event ON outbox(event_id);
PRAGMA user_version = 8;
";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub key: Key,
    /// What they call themselves; empty if whoever made the group didn't know.
    pub name: String,
    /// The `rev` of the list that let them in, so an old goodbye can't take out
    /// someone who was asked back.
    pub since: u64,
}

/// Whether I'm in a group.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    In,
    /// I left, but its list still has me.
    Leaving,
    Out,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: GroupId,
    /// What the id is made from, with the owner's key.
    pub nonce: [u8; 16],
    pub name: String,
    /// Who made it: the only one who decides who's in.
    pub owner: Key,
    /// Everyone in it, me included.
    pub members: Vec<Member>,
    /// People no longer in it.
    pub past: Vec<Member>,
    pub rev: u64,
    pub standing: Standing,
    /// Taken off my list, with its messages.
    pub hidden: bool,
    pub joined: i64,
}

impl Group {
    pub fn has(&self, key: &Key) -> bool {
        self.members.iter().any(|m| m.key == *key)
    }

    fn since(&self, key: &Key) -> u64 {
        let m = self.members.iter().find(|m| m.key == *key);
        m.map_or(0, |m| m.since)
    }

    /// The name someone gave themselves, also after they left.
    pub fn name_of(&self, key: &Key) -> Option<&str> {
        let mut all = self.members.iter().chain(&self.past);
        let m = all.find(|m| m.key == *key)?;
        Some(&m.name).filter(|n| !n.is_empty()).map(|n| n.as_str())
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[allow(clippy::large_enum_variant)] // Made and used right away.
pub enum GroupBody {
    /// A message, edit, delete, reaction or pin.
    Chat(EventBody),
    /// The group itself. Only its owner's counts, and only the highest `rev`.
    Info {
        nonce: [u8; 16],
        name: String,
        members: Vec<Member>,
        rev: u64,
    },
    /// The author is out. `since` is theirs in the list they left.
    Leave { since: u64 },
    /// The author's new name.
    Name(String),
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct Payload {
    group: GroupId,
    id: [u8; 16],
    ts: i64,
    body: GroupBody,
}

/// An event anyone can pass on and nobody but its author can make.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Signed {
    pub author: Key,
    /// The JSON exactly as it was signed.
    payload: String,
    sig: String,
}

impl Signed {
    fn bytes(payload: &str) -> Vec<u8> {
        [SIGNING, payload.as_bytes()].concat()
    }

    fn seal(me: &SecretKey, p: &Payload) -> Result<Signed, ApplyError> {
        let payload = serde_json::to_string(p).map_err(io)?;
        let sig = hex::encode(me.sign(&Self::bytes(&payload)).to_bytes());
        Ok(Signed {
            author: *me.public().as_bytes(),
            payload,
            sig,
        })
    }

    /// What it says, if its author really said it.
    fn open(&self) -> Option<Payload> {
        let sig: [u8; 64] = hex::decode(&self.sig).ok()?.try_into().ok()?;
        PublicKey::from_bytes(&self.author)
            .ok()?
            .verify(&Self::bytes(&self.payload), &Signature::from_bytes(&sig))
            .ok()?;
        serde_json::from_str(&self.payload).ok()
    }

    /// A move in a game, which apps before `GAMES_SINCE` would lose.
    pub(crate) fn is_move(&self) -> bool {
        let p = serde_json::from_str::<Payload>(&self.payload);
        p.is_ok_and(|p| matches!(p.body, GroupBody::Chat(EventBody::Move { .. })))
    }

    /// Which group it's for, without checking who said so (for my own outbox).
    fn group(&self) -> Option<GroupId> {
        let p: Payload = serde_json::from_str(&self.payload).ok()?;
        Some(p.group)
    }
}

/// Nobody can choose a group's id, so it can't be made to look like a person's key.
fn group_id(owner: &Key, nonce: &[u8; 16]) -> GroupId {
    let mut h = blake3::Hasher::new();
    h.update(b"yakluu group 1\n").update(owner).update(nonce);
    *h.finalize().as_bytes()
}

fn clean_group_name(name: &str) -> Option<String> {
    let n: String = name.chars().filter(|c| !c.is_control()).collect();
    let n = n.trim();
    (!n.is_empty() && n.chars().count() <= MAX_GROUP_NAME).then(|| n.into())
}

fn valid_member_name(name: &str) -> bool {
    name.chars().count() <= MAX_NAME && !name.chars().any(char::is_control)
}

fn valid_members(members: &[Member]) -> bool {
    let keys: HashSet<_> = members.iter().map(|m| m.key).collect();
    keys.len() == members.len()
        && members.len() <= MAX_MEMBERS
        && members.iter().all(|m| valid_member_name(&m.name))
}

impl Store {
    /// My identity key, which signs what I say in groups.
    pub fn set_identity(&self, secret: [u8; 32]) {
        let _ = self.identity.set(SecretKey::from_bytes(&secret));
    }

    pub fn me(&self) -> Option<Key> {
        self.identity.get().map(|s| *s.public().as_bytes())
    }

    /// A new id for something of mine.
    pub fn my_id(&self, now: i64) -> [u8; 16] {
        let id = new_id(now);
        self.me().map_or(id, |me| own(id, &me))
    }

    pub fn group(&self, id: &GroupId) -> Result<Option<Group>, StoreError> {
        let j: Option<String> = self
            .db()
            .query_row("SELECT json FROM groups WHERE id = ?1", [&id[..]], |r| {
                r.get(0)
            })
            .optional()
            .map_err(io)?;
        j.map(|j| serde_json::from_str(&j).map_err(io)).transpose()
    }

    /// Every group, those off my list included.
    fn all_groups(&self) -> Result<Vec<Group>, StoreError> {
        let db = self.db();
        let mut q = db.prepare("SELECT json FROM groups").map_err(io)?;
        let rows = q.query_map([], |r| r.get::<_, String>(0)).map_err(io)?;
        rows.map(|j| serde_json::from_str(&j.map_err(io)?).map_err(io))
            .collect()
    }

    /// The groups to show, in the order I joined them.
    pub fn groups(&self) -> Result<Vec<Group>, StoreError> {
        let mut all = self.all_groups()?;
        all.retain(|g| !g.hidden);
        all.sort_by_key(|g| g.joined);
        Ok(all)
    }

    /// No room for another group. Those I deleted don't count.
    fn groups_full(&self) -> Result<bool, StoreError> {
        Ok(self.groups()?.len() >= MAX_GROUPS)
    }

    fn save_group(&self, g: &Group) -> Result<(), StoreError> {
        let json = serde_json::to_string(g).map_err(io)?;
        self.db()
            .execute(
                "INSERT OR REPLACE INTO groups (id, json) VALUES (?1, ?2)",
                params![&g.id[..], json],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Everyone to keep a connection with: my contacts, and the people in my groups.
    pub fn peers(&self) -> Result<Vec<Key>, StoreError> {
        let mut out: Vec<Key> = self.contacts()?.iter().map(|c| c.key).collect();
        let me = self.me();
        let groups = self.all_groups()?;
        let members = groups
            .iter()
            .filter(|g| g.standing != Standing::Out)
            .flat_map(|g| g.members.iter().map(|m| m.key));
        for k in members {
            if Some(k) != me && !out.contains(&k) {
                out.push(k);
            }
        }
        Ok(out)
    }

    /// Whether `key` may have what's in the chat `chat`: its contact, or a member of
    /// the group while I'm in it.
    pub fn in_chat(&self, chat: &Key, key: &Key) -> Result<bool, StoreError> {
        if chat == key {
            return Ok(true);
        }
        let g = self.group(chat)?;
        Ok(g.is_some_and(|g| g.standing == Standing::In && g.has(key)))
    }

    /// The groups I'm in with `key`.
    pub(crate) fn groups_with(&self, key: &Key) -> Result<Vec<GroupId>, StoreError> {
        let all = self.all_groups()?;
        let with = |g: &&Group| g.standing == Standing::In && g.has(key);
        Ok(all.iter().filter(with).map(|g| g.id).collect())
    }

    /// Who hasn't confirmed one of my group messages yet.
    pub fn waiting_for(&self, id: &MsgId) -> Result<Vec<Key>, StoreError> {
        let db = self.db();
        let mut q = db
            .prepare("SELECT contact FROM outbox WHERE event_id = ?1 ORDER BY seq")
            .map_err(io)?;
        let rows = q.query_map([&id[..]], |r| r.get(0)).map_err(io)?;
        rows.map(|r| r.map_err(io)).collect()
    }

    /// Everyone something is queued for.
    pub(crate) fn queued_for(&self) -> Result<HashSet<Key>, StoreError> {
        let db = self.db();
        let mut q = db
            .prepare("SELECT DISTINCT contact FROM outbox")
            .map_err(io)?;
        let rows = q.query_map([], |r| r.get(0)).map_err(io)?;
        rows.map(|r| r.map_err(io)).collect()
    }

    fn group_seen(&self, id: &[u8; 16]) -> Result<bool, StoreError> {
        self.db()
            .query_row("SELECT 1 FROM group_seen WHERE id = ?1", [&id[..]], |_| {
                Ok(())
            })
            .optional()
            .map(|r| r.is_some())
            .map_err(io)
    }

    fn see_group_event(&self, id: &[u8; 16]) -> Result<(), StoreError> {
        let db = self.db();
        db.execute(
            "INSERT OR IGNORE INTO group_seen (id) VALUES (?1)",
            [&id[..]],
        )
        .map_err(io)?;
        db.execute(
            "DELETE FROM group_seen WHERE seq <= (SELECT max(seq) FROM group_seen) - ?1",
            [SEEN_KEPT],
        )
        .map_err(io)?;
        Ok(())
    }

    /// Notes that `author` deleted `msg`, in case it's still on its way here.
    fn note_group_delete(&self, msg: &MsgId, author: &Key) -> Result<(), StoreError> {
        self.db()
            .execute(
                "INSERT OR IGNORE INTO group_deletes (msg, author) VALUES (?1, ?2)",
                [&msg[..], &author[..]],
            )
            .map_err(io)?;
        self.db()
            .execute(
                "DELETE FROM group_deletes
                 WHERE rowid <= (SELECT max(rowid) FROM group_deletes) - ?1",
                [SEEN_KEPT],
            )
            .map_err(io)?;
        Ok(())
    }

    /// Queues what someone else said to `to`, letting go of the oldest if there's
    /// too much. News of who's in is never let go.
    fn pass_on(&self, to: &Key, ev: &Event, news: bool) -> Result<(), StoreError> {
        self.enqueue(to, ev)?;
        if news {
            return Ok(());
        }
        let db = self.db();
        db.execute(
            "INSERT INTO group_passed (seq, contact, size)
             SELECT seq, contact, length(json) FROM outbox WHERE seq = last_insert_rowid()",
            [],
        )
        .map_err(io)?;
        let full: bool = db
            .query_row(
                "SELECT count(*) > ?2 OR sum(size) > ?3 FROM group_passed WHERE contact = ?1",
                params![&to[..], MAX_PASSED, MAX_PASSED_BYTES],
                |r| r.get(0),
            )
            .map_err(io)?;
        if full {
            db.execute(
                "DELETE FROM outbox WHERE seq IN (SELECT seq FROM (
                    SELECT seq, row_number() OVER newest AS n, sum(size) OVER newest AS bytes
                    FROM group_passed WHERE contact = ?1 WINDOW newest AS (ORDER BY seq DESC)
                 ) WHERE n > ?2 OR bytes > ?3)",
                params![&to[..], MAX_PASSED, MAX_PASSED_BYTES],
            )
            .map_err(io)?;
        }
        Ok(())
    }

    fn group_deleted(&self, msg: &MsgId, author: &Key) -> Result<bool, StoreError> {
        self.db()
            .query_row(
                "SELECT 1 FROM group_deletes WHERE msg = ?1 AND author = ?2",
                [&msg[..], &author[..]],
                |_| Ok(()),
            )
            .optional()
            .map(|r| r.is_some())
            .map_err(io)
    }
}

// ---- Sending ----

/// Signs `body` as me and queues it to everyone in `to`.
fn post_to(
    store: &Store,
    group: &GroupId,
    to: &[Key],
    id: [u8; 16],
    ts: i64,
    body: GroupBody,
) -> Result<(), ApplyError> {
    let me = store.identity.get().ok_or(ApplyError::NotInGroup)?;
    let signed = Signed::seal(
        me,
        &Payload {
            group: *group,
            id,
            ts,
            body,
        },
    )?;
    let ev = Event {
        id,
        ts,
        body: EventBody::Group(signed),
    };
    let me = *me.public().as_bytes();
    for k in to.iter().filter(|k| **k != me) {
        store.enqueue(k, &ev)?;
    }
    store.see_group_event(&id)?;
    Ok(())
}

fn keys(members: &[Member]) -> Vec<Key> {
    members.iter().map(|m| m.key).collect()
}

/// Queues something I did in the group's chat.
pub(crate) fn post_chat(
    store: &Store,
    g: &Group,
    id: [u8; 16],
    ts: i64,
    body: EventBody,
) -> Result<(), ApplyError> {
    if g.standing != Standing::In {
        return Err(ApplyError::NotInGroup);
    }
    post_to(
        store,
        &g.id,
        &keys(&g.members),
        id,
        ts,
        GroupBody::Chat(body),
    )
}

fn post_now(store: &Store, g: &Group, to: &[Key], body: GroupBody) -> Result<(), ApplyError> {
    let now = now_ms();
    post_to(store, &g.id, to, store.my_id(now), now, body)
}

/// One of my messages was deleted: whoever hasn't got it yet never will.
pub(crate) fn unsend(store: &Store, g: &Group, id: &MsgId) -> Result<(), ApplyError> {
    for k in keys(&g.members) {
        store.ack(&k, id)?;
    }
    Ok(())
}

/// Takes what's queued to `peer` about the group out of the outbox. Returns my
/// messages that nobody else was waiting for, which now count as delivered.
fn drop_queued(store: &Store, peer: &Key, group: &GroupId) -> Result<Vec<MsgId>, ApplyError> {
    let mut done = vec![];
    for ev in store.pending(peer)? {
        if !matches!(&ev.body, EventBody::Group(s) if s.group().as_ref() == Some(group)) {
            continue;
        }
        store.ack(peer, &ev.id)?;
        if store.waiting_for(&ev.id)?.is_empty() && mark_delivered(store, &ev.id)?.is_some() {
            done.push(ev.id);
        }
    }
    Ok(done)
}

/// Puts the new list in place: who's gone is remembered by name, and gets no more.
fn set_members(
    store: &Store,
    g: &mut Group,
    members: Vec<Member>,
) -> Result<Vec<MsgId>, ApplyError> {
    let old = std::mem::replace(&mut g.members, members);
    let now: HashSet<Key> = g.members.iter().map(|m| m.key).collect();
    let mut done = vec![];
    g.past.retain(|p| !now.contains(&p.key));
    for m in old.into_iter().filter(|m| !now.contains(&m.key)) {
        done.extend(drop_queued(store, &m.key, &g.id)?);
        g.past.push(m);
    }
    let extra = g.past.len().saturating_sub(MAX_PAST);
    g.past.drain(..extra);
    Ok(done)
}

/// The owner's change to the group, told to everyone in it before or after.
fn change(
    store: &Store,
    g: &mut Group,
    name: String,
    members: Vec<Member>,
) -> Result<Vec<MsgId>, ApplyError> {
    let mut to = keys(&g.members);
    to.extend(keys(&members).iter().filter(|k| !g.has(k)));
    let done = set_members(store, g, members)?;
    g.name = name;
    g.rev += 1;
    store.save_group(g)?;
    let info = GroupBody::Info {
        nonce: g.nonce,
        name: g.name.clone(),
        members: g.members.clone(),
        rev: g.rev,
    };
    post_now(store, g, &to, info)?;
    Ok(done)
}

/// Contacts as members, by the names they gave themselves (never my nicknames).
fn as_members(store: &Store, who: &[Key], since: u64) -> Result<Vec<Member>, ApplyError> {
    who.iter()
        .map(|k| {
            let c = store.contact(k)?.ok_or(ApplyError::NotFound)?;
            let name = c.name.filter(|n| valid_member_name(n)).unwrap_or_default();
            Ok(Member {
                key: *k,
                name,
                since,
            })
        })
        .collect()
}

fn owned(store: &Store, id: &GroupId) -> Result<Group, ApplyError> {
    let g = store.group(id)?.ok_or(ApplyError::NotFound)?;
    if g.standing != Standing::In {
        return Err(ApplyError::NotInGroup);
    }
    if Some(g.owner) != store.me() {
        return Err(ApplyError::NotOwner);
    }
    Ok(g)
}

pub fn create(store: &Store, name: &str, who: &[Key]) -> Result<Group, ApplyError> {
    let me = store.me().ok_or(ApplyError::NotInGroup)?;
    let name = clean_group_name(name).ok_or(ApplyError::BadGroupName)?;
    store.atomically(|| {
        if store.groups_full()? {
            return Err(ApplyError::TooManyGroups);
        }
        let mine = store.my_profile()?.name.trim().to_string();
        let mut members = vec![Member {
            key: me,
            name: Some(mine)
                .filter(|n| valid_member_name(n))
                .unwrap_or_default(),
            since: 1,
        }];
        members.extend(as_members(store, who, 1)?);
        if members.len() < 2 || !valid_members(&members) {
            return Err(ApplyError::GroupSize);
        }
        let nonce = rand::random();
        let mut g = Group {
            id: group_id(&me, &nonce),
            nonce,
            name: name.clone(),
            owner: me,
            members: vec![],
            past: vec![],
            rev: 0,
            standing: Standing::In,
            hidden: false,
            joined: now_ms(),
        };
        change(store, &mut g, name, members)?;
        Ok(g)
    })
}

pub fn rename(store: &Store, id: &GroupId, name: &str) -> Result<Group, ApplyError> {
    let name = clean_group_name(name).ok_or(ApplyError::BadGroupName)?;
    store.atomically(|| {
        let mut g = owned(store, id)?;
        let members = g.members.clone();
        change(store, &mut g, name, members)?;
        Ok(g)
    })
}

pub fn add(store: &Store, id: &GroupId, who: &[Key]) -> Result<Group, ApplyError> {
    store.atomically(|| {
        let mut g = owned(store, id)?;
        let new: Vec<Key> = who.iter().filter(|k| !g.has(k)).copied().collect();
        let mut members = g.members.clone();
        members.extend(as_members(store, &new, g.rev + 1)?);
        if !valid_members(&members) {
            return Err(ApplyError::GroupSize);
        }
        let name = g.name.clone();
        change(store, &mut g, name, members)?;
        Ok(g)
    })
}

/// Also returns my messages that now count as delivered.
pub fn remove(store: &Store, id: &GroupId, who: &Key) -> Result<(Group, Vec<MsgId>), ApplyError> {
    store.atomically(|| {
        let mut g = owned(store, id)?;
        if *who == g.owner || !g.has(who) {
            return Err(ApplyError::NotFound);
        }
        let mut members = g.members.clone();
        members.retain(|m| m.key != *who);
        let name = g.name.clone();
        let done = change(store, &mut g, name, members)?;
        Ok((g, done))
    })
}

pub fn leave(store: &Store, id: &GroupId) -> Result<Group, ApplyError> {
    store.atomically(|| {
        let mut g = store.group(id)?.ok_or(ApplyError::NotFound)?;
        if g.standing == Standing::In {
            let me = store.me().ok_or(ApplyError::NotInGroup)?;
            let since = g.since(&me);
            post_now(store, &g, &keys(&g.members), GroupBody::Leave { since })?;
            // The owner confirms it, except that they're out themselves.
            let alone = g.owner == me || !g.has(&g.owner);
            g.standing = if alone {
                Standing::Out
            } else {
                Standing::Leaving
            };
            store.save_group(&g)?;
        }
        Ok(g)
    })
}

/// Takes a group I'm no longer in off my list, with its messages.
pub fn hide(store: &Store, id: &GroupId) -> Result<(), ApplyError> {
    store.atomically(|| {
        let mut g = store.group(id)?.ok_or(ApplyError::NotFound)?;
        if g.standing == Standing::In {
            return Err(ApplyError::NotAllowed);
        }
        g.hidden = true;
        store.save_group(&g)?;
        store.drop_chat(id)?;
        Ok(())
    })
}

/// Tells my groups what I'm called now.
pub(crate) fn broadcast_name(store: &Store, name: &str) -> Result<(), ApplyError> {
    let Some(me) = store.me() else { return Ok(()) };
    for mut g in store.all_groups()? {
        if g.standing != Standing::In || g.name_of(&me) == Some(name) {
            continue;
        }
        name_member(&mut g, &me, name);
        store.save_group(&g)?;
        post_now(store, &g, &keys(&g.members), GroupBody::Name(name.into()))?;
    }
    Ok(())
}

fn name_member(g: &mut Group, who: &Key, name: &str) {
    if let Some(m) = g.members.iter_mut().find(|m| m.key == *who) {
        m.name = name.into();
    }
}

// ---- Receiving ----

/// Applies a group event that `peer` gave us, and queues it to the others.
/// Runs inside `apply_remote`'s transaction.
pub(crate) fn apply(
    store: &Store,
    peer: &Key,
    ev: &Event,
    signed: &Signed,
) -> Result<Applied, ApplyError> {
    let none = Ok(Applied::default());
    let Some(me) = store.me() else { return none };
    // They have it, so they needn't get it from me.
    store.ack(peer, &ev.id)?;
    if signed.author == me || store.group_seen(&ev.id)? {
        return none;
    }
    let p = signed.open().ok_or(ApplyError::Invalid)?;
    let author = signed.author;
    // Events are known by their ids: nobody may use up another's.
    if p.id != ev.id || !is_own(&p.id, &author) {
        return Err(ApplyError::Invalid);
    }
    let known = store.group(&p.group)?;
    let mut out = Applied::default();
    let news = matches!(p.body, GroupBody::Info { .. } | GroupBody::Leave { .. });
    let g = match p.body {
        GroupBody::Info {
            nonce,
            name,
            members,
            rev,
        } => {
            if p.group != group_id(&author, &nonce) {
                return Err(ApplyError::Invalid);
            }
            let Some(g) = take_info(store, known, &author, nonce, name, members, rev, &mut out)?
            else {
                return none;
            };
            out.groups.push(g.id);
            g
        }
        body => {
            // The invitation is still waiting.
            let known = Some(known.ok_or(ApplyError::NotYet)?);
            let known = known.filter(|g| g.has(&author));
            // Nobody is left to confirm that I'm leaving.
            if let (Some(g), GroupBody::Leave { since }) = (&known, &body) {
                if g.standing == Standing::Leaving
                    && g.owner == author
                    && *since >= g.since(&author)
                {
                    let g = Group {
                        standing: Standing::Out,
                        ..g.clone()
                    };
                    store.save_group(&g)?;
                    store.see_group_event(&ev.id)?;
                    out.groups.push(g.id);
                    return Ok(out);
                }
            }
            let Some(mut g) = known.filter(|g| g.standing == Standing::In) else {
                return none;
            };
            out = apply_member(store, &me, &mut g, &author, p.id, p.ts, body)?;
            g
        }
    };
    store.see_group_event(&ev.id)?;
    if g.standing == Standing::In {
        let skip = [me, author, *peer];
        let ev = Event {
            id: ev.id,
            ts: ev.ts,
            body: EventBody::Group(signed.clone()),
        };
        for k in keys(&g.members).iter().filter(|k| !skip.contains(k)) {
            store.pass_on(k, &ev, news)?;
            out.passed_on = true;
        }
    }
    Ok(out)
}

/// The owner's word on the group. None if it changes nothing here.
#[allow(clippy::too_many_arguments)]
fn take_info(
    store: &Store,
    known: Option<Group>,
    author: &Key,
    nonce: [u8; 16],
    name: String,
    members: Vec<Member>,
    rev: u64,
    out: &mut Applied,
) -> Result<Option<Group>, ApplyError> {
    let me = store.me().ok_or(ApplyError::NotInGroup)?;
    let name = clean_group_name(&name).ok_or(ApplyError::Invalid)?;
    if !valid_members(&members) {
        return Err(ApplyError::Invalid);
    }
    let listed = members.iter().any(|m| m.key == me);
    let (mut g, fresh) = match known {
        Some(g) if rev > g.rev => (g, false),
        Some(_) => return Ok(None),
        None if !listed => return Ok(None),
        None => {
            // Only someone I know can put me in a group. It waits with them until then,
            // or until there's room.
            if store.contact(author)?.is_none() || store.groups_full()? {
                return Err(ApplyError::NotYet);
            }
            let g = Group {
                id: group_id(author, &nonce),
                nonce,
                name: name.clone(),
                owner: *author,
                members: vec![],
                past: vec![],
                rev: 0,
                standing: Standing::Out,
                hidden: false,
                joined: now_ms(),
            };
            (g, true)
        }
    };
    let was = g.standing;
    let new = members.iter().find(|m| m.key == me).map_or(0, |m| m.since);
    let back = new > g.since(&me);
    g.standing = match (was, listed) {
        (_, false) => Standing::Out,
        // It was written before word of my leaving got there.
        (Standing::Leaving, true) if !back => Standing::Leaving,
        (_, true) => Standing::In,
    };
    out.changed.extend(set_members(store, &mut g, members)?);
    g.name = name;
    g.rev = rev;
    if g.standing == Standing::In && was != Standing::In {
        g.hidden = false;
        if !fresh {
            g.joined = now_ms();
        }
    }
    let mine = store.my_profile()?.name.trim().to_string();
    let rename = g.standing == Standing::In
        && was != Standing::In
        && !mine.is_empty()
        && g.name_of(&me) != Some(&mine);
    if rename {
        name_member(&mut g, &me, &mine);
    }
    if g.standing == Standing::Out {
        for k in keys(&g.members) {
            out.changed.extend(drop_queued(store, &k, &g.id)?);
        }
    }
    store.save_group(&g)?;
    if rename {
        post_now(store, &g, &keys(&g.members), GroupBody::Name(mine))?;
    }
    Ok(Some(g))
}

/// Something a member did.
fn apply_member(
    store: &Store,
    me: &Key,
    g: &mut Group,
    author: &Key,
    id: [u8; 16],
    ts: i64,
    body: GroupBody,
) -> Result<Applied, ApplyError> {
    let mut out = Applied::default();
    match body {
        GroupBody::Chat(body) => {
            match &body {
                EventBody::Msg { id: msg, .. } => {
                    if *msg != id {
                        return Err(ApplyError::Invalid);
                    }
                    if store.group_deleted(msg, author)? {
                        return Ok(out);
                    }
                }
                EventBody::Delete { id: msg } => store.note_group_delete(msg, author)?,
                EventBody::Profile { .. } | EventBody::Group(_) => return Err(ApplyError::Invalid),
                _ => {}
            }
            let mut out = apply_chat(store, &g.id, Some(author), ts, &body)?;
            out.chat = Some(g.id);
            return Ok(out);
        }
        // They were asked back since.
        GroupBody::Leave { since } if since < g.since(author) => {}
        GroupBody::Leave { .. } => {
            let mut members = g.members.clone();
            members.retain(|m| m.key != *author);
            if g.owner == *me {
                let name = g.name.clone();
                out.changed = change(store, g, name, members)?;
                out.passed_on = true;
            } else {
                out.changed = set_members(store, g, members)?;
                store.save_group(g)?;
            }
        }
        GroupBody::Name(name) => {
            if name.trim().is_empty() || !valid_member_name(&name) {
                return Err(ApplyError::Invalid);
            }
            name_member(g, author, name.trim());
            store.save_group(g)?;
        }
        GroupBody::Info { .. } => return Err(ApplyError::Invalid),
    }
    out.groups.push(g.id);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::*;
    use crate::model::*;

    /// Computers with their stores, and which contacts they have.
    struct Net(Vec<Store>);

    const A: usize = 0;
    const B: usize = 1;
    const C: usize = 2;
    const D: usize = 3;
    const NAMES: [&str; 4] = ["Marco", "Sofía", "Pablo", "Lucía"];

    fn person(key: Key, name: &str) -> Contact {
        Contact {
            key,
            nickname: Some(format!("nick {name}")),
            name: Some(name.into()),
            avatar: None,
            added_at: 0,
        }
    }

    impl Net {
        /// Everyone knows A; the others don't know each other.
        fn new() -> Net {
            let n = Net((1..=4u8)
                .map(|i| {
                    let s = Store::open_in_memory(&[9; 32]).unwrap();
                    s.set_identity([i; 32]);
                    let name = NAMES[i as usize - 1].to_string();
                    s.set_my_profile(&Profile { name, avatar: None }).unwrap();
                    s
                })
                .collect());
            for (i, name) in NAMES.iter().enumerate().skip(1) {
                n.0[A].add_contact(&person(n.key(i), name)).unwrap();
                n.0[i].add_contact(&person(n.key(A), NAMES[A])).unwrap();
            }
            n
        }

        fn key(&self, i: usize) -> Key {
            self.0[i].me().unwrap()
        }

        /// Hands over what `from` has queued for `to`, and confirms it.
        fn pass(&self, from: usize, to: usize) -> Vec<Applied> {
            let mut out = vec![];
            for ev in self.0[from].pending(&self.key(to)).unwrap() {
                match apply_remote(&self.0[to], &self.key(from), &ev) {
                    Ok(a) => out.push(a),
                    Err(ApplyError::NotYet) => continue,
                    Err(_) => {}
                }
                self.0[from].ack(&self.key(to), &ev.id).unwrap();
            }
            out
        }

        /// Everyone in `on` talks until there's nothing left to say.
        fn settle(&self, on: &[usize]) {
            for _ in 0..20 {
                for &i in on {
                    for &j in on {
                        if i != j {
                            self.pass(i, j);
                        }
                    }
                }
            }
        }

        fn group(&self, who: &[usize]) -> GroupId {
            let who: Vec<Key> = who.iter().map(|i| self.key(*i)).collect();
            let id = create(&self.0[A], "Map team", &who).unwrap().id;
            self.settle(&[A, B, C, D]);
            id
        }

        fn texts(&self, i: usize, g: &GroupId) -> Vec<String> {
            let l = self.0[i].messages(g, 100, None).unwrap();
            l.into_iter().map(|m| m.body).collect()
        }

        fn say(&self, i: usize, g: &GroupId, text: &str) -> Message {
            // Messages of the same millisecond have no order of their own.
            std::thread::sleep(std::time::Duration::from_millis(1));
            local_send(&self.0[i], g, text, None, vec![]).unwrap()
        }

        /// `author` signs `body` for `g`, and `to` gets it from `via`.
        fn send_raw(
            &self,
            author: usize,
            via: usize,
            to: usize,
            g: &GroupId,
            body: GroupBody,
        ) -> Result<Applied, ApplyError> {
            let mut body = body;
            let id = match &mut body {
                GroupBody::Chat(EventBody::Msg { id, .. }) => {
                    *id = own(*id, &self.key(author));
                    *id
                }
                _ => own(new_id(now_ms()), &self.key(author)),
            };
            self.send_as(author, via, to, g, id, body)
        }

        /// The same, under an id of their choosing.
        fn send_as(
            &self,
            author: usize,
            via: usize,
            to: usize,
            g: &GroupId,
            id: [u8; 16],
            body: GroupBody,
        ) -> Result<Applied, ApplyError> {
            let p = Payload {
                group: *g,
                id,
                ts: now_ms(),
                body,
            };
            let signed = Signed::seal(self.0[author].identity.get().unwrap(), &p).unwrap();
            let ev = Event {
                id,
                ts: p.ts,
                body: EventBody::Group(signed),
            };
            apply_remote(&self.0[to], &self.key(via), &ev)
        }
    }

    fn msg_body(text: &str) -> EventBody {
        EventBody::Msg {
            id: new_id(now_ms()),
            body: text.into(),
            reply_to: None,
            attachments: vec![],
            preview: None,
            emojis: vec![],
        }
    }

    #[test]
    fn a_group_reaches_everyone_and_they_talk() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        for i in [A, B, C] {
            let got = n.0[i].group(&g).unwrap().unwrap();
            assert_eq!((got.name.as_str(), got.members.len()), ("Map team", 3));
            assert_eq!(got.standing, Standing::In);
        }
        assert_eq!(n.0[D].group(&g).unwrap(), None);
        // B and C aren't each other's contacts, and stay that way.
        assert!(n.0[B].contact(&n.key(C)).unwrap().is_none());
        let mut peers = n.0[B].peers().unwrap();
        peers.sort();
        let mut want = vec![n.key(A), n.key(C)];
        want.sort();
        assert_eq!(peers, want);
        let hi = n.say(B, &g, "hi all");
        assert_eq!(n.0[B].waiting_for(&hi.id).unwrap(), [n.key(A), n.key(C)]);
        n.settle(&[A, B, C]);
        assert!(n.0[B].waiting_for(&hi.id).unwrap().is_empty());
        for i in [A, C] {
            let m = n.0[i].message(&hi.id).unwrap().unwrap();
            assert_eq!((m.contact, m.from, m.from_me), (g, Some(n.key(B)), false));
        }
    }

    #[test]
    fn my_nicknames_never_leave() {
        let n = Net::new();
        let who: Vec<Key> = vec![n.key(B), n.key(C)];
        create(&n.0[A], "Map team", &who).unwrap();
        let json = serde_json::to_string(&n.0[A].pending(&n.key(B)).unwrap()).unwrap();
        assert!(json.contains("Pablo") && !json.contains("nick"));
    }

    #[test]
    fn others_pass_it_on_when_the_author_is_off() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let m = n.say(B, &g, "before I go");
        n.settle(&[A, B]);
        // B is off now. C hears from A.
        n.settle(&[A, C]);
        assert_eq!(n.texts(C, &g), ["before I go"]);
        local_edit(&n.0[B], &m.id, "changed").unwrap();
        local_react(&n.0[A], &m.id, "👍", true).unwrap();
        n.settle(&[A, B, C]);
        for i in [A, B, C] {
            assert_eq!(n.texts(i, &g), ["changed"]);
        }
        let seen = n.0[C].message(&m.id).unwrap().unwrap();
        assert_eq!(seen.others, [("👍".to_string(), n.key(A))]);
        assert!(seen.reactions.is_empty());
        let mine = n.0[A].message(&m.id).unwrap().unwrap();
        assert_eq!(mine.reactions, [("👍".to_string(), true)]);
    }

    #[test]
    fn a_late_copy_changes_nothing() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let m = n.say(A, &g, "hello");
        n.settle(&[A, B, C]);
        local_react(&n.0[A], &m.id, "👍", true).unwrap();
        let old = n.0[A].pending(&n.key(C)).unwrap();
        n.settle(&[A, B, C]);
        local_react(&n.0[A], &m.id, "👍", false).unwrap();
        n.settle(&[A, B, C]);
        for ev in &old {
            let a = apply_remote(&n.0[C], &n.key(B), ev).unwrap();
            assert!(a.is_empty() && !a.passed_on);
        }
        assert!(n.0[C].message(&m.id).unwrap().unwrap().others.is_empty());
    }

    #[test]
    fn deleted_before_it_arrives_never_shows() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let m = n.say(A, &g, "oops");
        let copy = n.0[A].pending(&n.key(B)).unwrap();
        local_delete(&n.0[A], &m.id).unwrap();
        // C hears of the delete first; the message then comes the long way round.
        n.pass(A, C);
        apply_remote(&n.0[C], &n.key(B), &copy[0]).unwrap();
        assert!(n.texts(C, &g).is_empty());
        // Someone else's word doesn't hide a message.
        let m = n.say(A, &g, "stays");
        let fake = GroupBody::Chat(EventBody::Delete { id: m.id });
        n.send_raw(B, B, C, &g, fake).unwrap();
        n.settle(&[A, B, C]);
        assert_eq!(n.texts(C, &g), ["stays"]);
    }

    #[test]
    fn nobody_speaks_for_another() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let m = n.say(A, &g, "mine");
        n.settle(&[A, B, C]);
        // B changes or deletes A's message.
        let edit = EventBody::Edit {
            id: m.id,
            body: "hacked".into(),
            emojis: vec![],
        };
        n.send_raw(B, B, C, &g, GroupBody::Chat(edit)).unwrap();
        let del = EventBody::Delete { id: m.id };
        n.send_raw(B, B, C, &g, GroupBody::Chat(del)).unwrap();
        assert_eq!(n.texts(C, &g), ["mine"]);
        // B passes on something it changed, or signed as someone else.
        n.say(A, &g, "again");
        for ev in n.0[A].pending(&n.key(C)).unwrap() {
            let EventBody::Group(mut s) = ev.body.clone() else {
                panic!()
            };
            s.payload = s.payload.replace("again", "hacked");
            let ev = Event {
                body: EventBody::Group(s),
                ..ev
            };
            let r = apply_remote(&n.0[C], &n.key(B), &ev);
            assert_eq!(r, Err(ApplyError::Invalid));
        }
        let EventBody::Group(s) = &n.0[A].pending(&n.key(C)).unwrap()[0].body.clone() else {
            panic!()
        };
        let ev = Event {
            id: new_id(now_ms()),
            ts: now_ms(),
            body: EventBody::Group(Signed {
                author: n.key(B),
                ..s.clone()
            }),
        };
        assert!(apply_remote(&n.0[C], &n.key(B), &ev).is_err());
        // An event under another id could be applied twice.
        let ev = Event {
            id: new_id(now_ms()),
            ts: 0,
            body: EventBody::Group(s.clone()),
        };
        assert!(apply_remote(&n.0[C], &n.key(B), &ev).is_err());
        assert_eq!(n.texts(C, &g), ["mine"]);
        // Only members have a say.
        let r = n.send_raw(D, D, A, &g, GroupBody::Chat(msg_body("let me in")));
        assert_eq!(r, Ok(Applied::default()));
        assert_eq!(n.texts(A, &g).len(), 2);
        // Nested and private things don't belong here.
        let profile = EventBody::Profile {
            name: "x".into(),
            avatar: None,
        };
        assert!(n.send_raw(B, B, C, &g, GroupBody::Chat(profile)).is_err());
    }

    const NONCE: [u8; 16] = [5; 16];

    fn info(rev: u64, members: Vec<Member>) -> GroupBody {
        GroupBody::Info {
            nonce: NONCE,
            name: "Mine now".into(),
            members,
            rev,
        }
    }

    #[test]
    fn only_the_owner_decides_who_is_in() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let me_and = |i: usize| {
            let k = [n.key(i), n.key(C)];
            k.map(|key| Member {
                key,
                name: String::new(),
                since: 1,
            })
            .to_vec()
        };
        let nonce = n.0[A].group(&g).unwrap().unwrap().nonce;
        let of = |rev, i| {
            let mut body = info(rev, me_and(i));
            if let GroupBody::Info { nonce: n, .. } = &mut body {
                *n = nonce;
            }
            body
        };
        assert!(n.send_raw(B, B, C, &g, of(99, B)).is_err());
        assert_eq!(n.0[C].group(&g).unwrap().unwrap().name, "Map team");
        assert_eq!(rename(&n.0[B], &g, "x"), Err(ApplyError::NotOwner));
        // An old list doesn't come back.
        n.send_raw(A, B, C, &g, of(1, A)).unwrap();
        assert_eq!(n.0[C].group(&g).unwrap().unwrap().members.len(), 3);
        // A new group: from a contact, with me in it, and not under a contact's key.
        let new = group_id(&n.key(A), &NONCE);
        let not_me = vec![me_and(A)[0].clone()];
        let bs = group_id(&n.key(B), &NONCE);
        let r = n.send_raw(B, A, C, &bs, info(1, me_and(B)));
        assert_eq!(r, Err(ApplyError::NotYet));
        n.send_raw(A, A, C, &new, info(1, not_me)).unwrap();
        let r = n.send_raw(A, A, C, &n.key(A), info(1, me_and(A)));
        assert_eq!(r, Err(ApplyError::Invalid));
        assert_eq!(n.0[C].groups().unwrap().len(), 1);
        let many = (0..11u8).map(|i| Member {
            key: [i; 32],
            name: String::new(),
            since: 1,
        });
        assert!(n.send_raw(A, A, C, &new, info(1, many.collect())).is_err());
        n.send_raw(A, A, C, &new, info(1, me_and(A))).unwrap();
        assert_eq!(n.0[C].groups().unwrap().len(), 2);
    }

    #[test]
    fn adding_removing_and_leaving() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        n.say(B, &g, "early");
        n.settle(&[A, B, C]);
        add(&n.0[A], &g, &[n.key(D)]).unwrap();
        // D hears of it from A and writes; B gets that from D before A's own word.
        n.pass(A, D);
        n.say(D, &g, "hello from D");
        n.pass(D, B);
        assert_eq!(n.texts(B, &g), ["early", "hello from D"]);
        n.settle(&[A, B, C, D]);
        // Newcomers see what's said from then on.
        assert_eq!(n.texts(D, &g), ["hello from D"]);

        remove(&n.0[A], &g, &n.key(B)).unwrap();
        n.say(A, &g, "without B");
        assert!(
            n.0[A].pending(&n.key(B)).unwrap().len() == 1,
            "only the news"
        );
        n.settle(&[A, B, C, D]);
        assert_eq!(n.0[B].group(&g).unwrap().unwrap().standing, Standing::Out);
        assert!(!n.texts(B, &g).contains(&"without B".to_string()));
        let r = local_send(&n.0[B], &g, "still here?", None, vec![]);
        assert_eq!(r, Err(ApplyError::NotInGroup));
        let r = n.send_raw(B, B, C, &g, GroupBody::Chat(msg_body("still here?")));
        assert_eq!(r, Ok(Applied::default()));
        let got = n.0[C].group(&g).unwrap().unwrap();
        assert_eq!(got.name_of(&n.key(B)), Some("Sofía"));
        assert!(!n.0[C].in_chat(&g, &n.key(B)).unwrap());

        leave(&n.0[C], &g).unwrap();
        // Written before word of it got there: C doesn't come back by accident.
        rename(&n.0[A], &g, "Lobby").unwrap();
        n.settle(&[A, C, D]);
        assert_eq!(n.0[C].group(&g).unwrap().unwrap().standing, Standing::Out);
        for i in [A, D] {
            assert_eq!(n.0[i].group(&g).unwrap().unwrap().members.len(), 2);
        }
        hide(&n.0[C], &g).unwrap();
        assert!(n.0[C].groups().unwrap().is_empty() && n.texts(C, &g).is_empty());
        // Asked back in, on purpose.
        add(&n.0[A], &g, &[n.key(C)]).unwrap();
        n.settle(&[A, C, D]);
        assert_eq!(n.0[C].groups().unwrap()[0].standing, Standing::In);
        n.say(C, &g, "back");
        n.settle(&[A, C, D]);
        assert!(n.texts(D, &g).contains(&"back".to_string()));
        assert_eq!(hide(&n.0[C], &g), Err(ApplyError::NotAllowed));
    }

    #[test]
    fn nobody_waits_for_someone_who_is_out() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let mine = n.say(A, &g, "hi");
        let theirs = n.say(B, &g, "hey");
        n.settle(&[A, B]);
        assert_eq!(n.0[A].waiting_for(&mine.id).unwrap(), [n.key(C)]);
        remove(&n.0[A], &g, &n.key(C)).unwrap();
        let status = |i: usize, id| n.0[i].message(id).unwrap().unwrap().status;
        assert_eq!(status(A, &mine.id), MessageStatus::Delivered);
        let news = n.pass(A, B);
        assert_eq!(news[0].changed, [theirs.id]);
        assert_eq!(status(B, &theirs.id), MessageStatus::Delivered);
    }

    #[test]
    fn the_group_goes_on_without_its_owner() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        leave(&n.0[A], &g).unwrap();
        n.settle(&[A, B, C]);
        n.say(B, &g, "just us");
        n.settle(&[A, B, C]);
        assert_eq!(n.texts(C, &g), ["just us"]);
        assert!(n.texts(A, &g).is_empty());
    }

    #[test]
    fn leaving_after_the_owner_is_done_at_once() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        leave(&n.0[A], &g).unwrap();
        n.settle(&[A, B, C]);
        // Nobody is left to confirm it.
        assert_eq!(leave(&n.0[B], &g).unwrap().standing, Standing::Out);
        n.settle(&[A, B, C]);
        assert!(!n.0[C].group(&g).unwrap().unwrap().has(&n.key(B)));
    }

    #[test]
    fn leaving_just_before_the_owner_does_is_done_too() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        assert_eq!(leave(&n.0[B], &g).unwrap().standing, Standing::Leaving);
        leave(&n.0[A], &g).unwrap();
        n.settle(&[A, B, C]);
        let got = n.0[B].group(&g).unwrap().unwrap();
        assert_eq!(got.standing, Standing::Out);
    }

    #[test]
    fn a_new_name_goes_round() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let p = Profile {
            name: "Sofi".into(),
            avatar: None,
        };
        set_my_profile_and_broadcast(&n.0[B], &p).unwrap();
        n.settle(&[A, B, C]);
        for i in [A, B, C] {
            let got = n.0[i].group(&g).unwrap().unwrap();
            assert_eq!(got.name_of(&n.key(B)), Some("Sofi"));
        }
    }

    #[test]
    fn pins_and_private_events_from_someone_in_a_group_only() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let m = n.say(A, &g, "read this");
        n.settle(&[A, B, C]);
        local_pin(&n.0[B], &m.id, true).unwrap();
        n.settle(&[A, B, C]);
        assert_eq!(n.0[C].pinned(&g).unwrap().len(), 1);
        // B isn't C's contact: a private message goes nowhere.
        let body = msg_body("psst");
        let EventBody::Msg { id, .. } = body else {
            panic!()
        };
        let ev = Event { id, ts: 1, body };
        assert!(apply_remote(&n.0[C], &n.key(B), &ev).unwrap().is_empty());
        assert_eq!(n.0[C].message(&id).unwrap(), None);
    }

    #[test]
    fn limits() {
        let n = Net::new();
        let b = n.key(B);
        assert_eq!(create(&n.0[A], "  ", &[b]), Err(ApplyError::BadGroupName));
        let long = "x".repeat(51);
        assert_eq!(create(&n.0[A], &long, &[b]), Err(ApplyError::BadGroupName));
        assert_eq!(create(&n.0[A], "x", &[]), Err(ApplyError::GroupSize));
        assert_eq!(create(&n.0[A], "x", &[b, b]), Err(ApplyError::GroupSize));
        assert_eq!(create(&n.0[A], "x", &[[7; 32]]), Err(ApplyError::NotFound));
        for _ in 0..MAX_GROUPS {
            create(&n.0[A], "x", &[b]).unwrap();
        }
        assert_eq!(create(&n.0[A], "x", &[b]), Err(ApplyError::TooManyGroups));
    }

    fn both(n: &Net, a: usize, b: usize) -> Vec<Member> {
        let name = String::new;
        let one = |i| Member {
            key: n.key(i),
            name: name(),
            since: 1,
        };
        vec![one(a), one(b)]
    }

    #[test]
    fn a_group_cant_stand_in_for_a_person() {
        let n = Net::new();
        // A makes a "group" that is really D's key, before B knows D.
        let _ = n.send_raw(A, A, B, &n.key(D), info(1, both(&n, A, B)));
        n.0[B].add_contact(&person(n.key(D), NAMES[D])).unwrap();
        local_send(&n.0[B], &n.key(D), "only for D", None, vec![]).unwrap();
        assert!(n.0[B].pending(&n.key(A)).unwrap().is_empty());
        assert_eq!(n.0[B].pending(&n.key(D)).unwrap().len(), 1);
    }

    #[test]
    fn nobody_uses_up_the_id_of_anothers_event() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let name = || GroupBody::Name("Sofi".into());
        // A message, a file and a change to the group, all seen by B first.
        let att = Attachment {
            id: own([3; 16], &n.key(A)),
            name: "a.bin".into(),
            mime: "a/b".into(),
            size: 1,
            hash: [0; 32],
            thumb: None,
            width: None,
            height: None,
            duration_ms: None,
        };
        let m = local_send(&n.0[A], &g, "real", None, vec![att.clone()]).unwrap();
        let _ = n.send_as(B, B, C, &g, m.id, name());
        let mut fake = msg_body("fake");
        if let EventBody::Msg { id, .. } = &mut fake {
            *id = m.id;
        }
        let _ = n.send_as(B, B, C, &g, m.id, GroupBody::Chat(fake.clone()));
        let mut thief = msg_body("thief");
        if let EventBody::Msg { attachments, .. } = &mut thief {
            attachments.push(att);
        }
        let _ = n.send_raw(B, B, C, &g, GroupBody::Chat(thief));
        // Or privately, where older apps make any id they like.
        n.0[C].add_contact(&person(n.key(B), NAMES[B])).unwrap();
        let ev = Event {
            id: [1; 16],
            ts: 1,
            body: fake,
        };
        apply_remote(&n.0[C], &n.key(B), &ev).unwrap();
        n.pass(A, C);
        assert_eq!(n.texts(C, &g), ["real"]);
        let got = n.0[C].message(&m.id).unwrap().unwrap();
        assert_eq!((got.from, got.attachments.len()), (Some(n.key(A)), 1));

        remove(&n.0[A], &g, &n.key(B)).unwrap();
        let id = n.0[A].pending(&n.key(C)).unwrap()[0].id;
        let _ = n.send_as(B, B, C, &g, id, name());
        n.pass(A, C);
        assert!(!n.0[C].group(&g).unwrap().unwrap().has(&n.key(B)));
    }

    #[test]
    fn an_invitation_from_someone_i_havent_added_waits() {
        let n = Net::new();
        n.0[B].add_contact(&person(n.key(C), NAMES[C])).unwrap();
        let g = create(&n.0[B], "Sofía's", &[n.key(C), n.key(A)])
            .unwrap()
            .id;
        n.say(B, &g, "hello");
        for ev in n.0[B].pending(&n.key(C)).unwrap() {
            let r = apply_remote(&n.0[C], &n.key(B), &ev);
            assert_eq!(r, Err(ApplyError::NotYet));
        }
        n.0[C].add_contact(&person(n.key(B), NAMES[B])).unwrap();
        n.settle(&[B, C]);
        assert_eq!(n.texts(C, &g), ["hello"]);
        // One that isn't for me is nothing to wait for.
        let ds = group_id(&n.key(D), &NONCE);
        let r = n.send_raw(D, D, C, &ds, info(1, both(&n, D, A)));
        assert_eq!(r, Ok(Applied::default()));
    }

    #[test]
    fn an_old_goodbye_doesnt_take_someone_out_again() {
        let n = Net::new();
        let g = n.group(&[B, C, D]);
        // C leaves and is asked back while D is off.
        leave(&n.0[C], &g).unwrap();
        n.settle(&[A, B, C]);
        add(&n.0[A], &g, &[n.key(C)]).unwrap();
        n.settle(&[A, B, C]);
        n.pass(A, D);
        n.pass(B, D);
        n.pass(C, D);
        assert!(n.0[D].group(&g).unwrap().unwrap().has(&n.key(C)));
        n.say(C, &g, "back");
        n.settle(&[A, B, C, D]);
        assert_eq!(n.texts(D, &g), ["back"]);
    }

    #[test]
    fn asked_back_before_hearing_i_was_out() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        leave(&n.0[C], &g).unwrap();
        n.pass(C, A);
        n.settle(&[A, B]);
        add(&n.0[A], &g, &[n.key(C)]).unwrap();
        // B only has the newest list to pass on.
        n.settle(&[A, B]);
        let news = n.0[A].pending(&n.key(C)).unwrap();
        apply_remote(&n.0[C], &n.key(B), news.last().unwrap()).unwrap();
        assert_eq!(n.0[C].group(&g).unwrap().unwrap().standing, Standing::In);
        n.settle(&[A, B, C]);
        n.say(A, &g, "welcome back");
        n.settle(&[A, B, C]);
        assert_eq!(n.texts(C, &g), ["welcome back"]);
    }

    #[test]
    fn groups_i_deleted_dont_count() {
        let n = Net::new();
        let who = [n.key(C)];
        for _ in 0..MAX_GROUPS {
            create(&n.0[A], "x", &who).unwrap();
        }
        let mine = create(&n.0[B], "Sofía's", &[n.key(A)]).unwrap().id;
        // Full: the invitation waits for room.
        let ev = n.0[B].pending(&n.key(A)).unwrap().remove(0);
        let r = apply_remote(&n.0[A], &n.key(B), &ev);
        assert_eq!(r, Err(ApplyError::NotYet));
        let old = n.0[A].groups().unwrap()[0].id;
        leave(&n.0[A], &old).unwrap();
        hide(&n.0[A], &old).unwrap();
        n.pass(B, A);
        assert!(n.0[A].group(&mine).unwrap().is_some());
        let old = n.0[A].groups().unwrap()[0].id;
        leave(&n.0[A], &old).unwrap();
        hide(&n.0[A], &old).unwrap();
        create(&n.0[A], "x", &who).unwrap();
    }

    #[test]
    fn whats_passed_on_to_someone_whos_off_has_a_limit() {
        let n = Net::new();
        let g = n.group(&[B, C]);
        let mine = n.say(B, &g, "from B itself");
        let max = MAX_PASSED as usize;
        for i in 0..max + 5 {
            n.say(A, &g, &format!("{i}"));
        }
        rename(&n.0[A], &g, "Lobby").unwrap();
        n.settle(&[A, B]);
        // The oldest messages went; what B said, and news of the group, stay.
        let queued = n.0[B].pending(&n.key(C)).unwrap();
        assert_eq!(queued.len(), max + 2);
        assert_eq!(queued[0].id, mine.id);
        n.settle(&[B, C]);
        assert_eq!(n.0[C].group(&g).unwrap().unwrap().name, "Lobby");
        assert_eq!(n.texts(C, &g).last(), Some(&format!("{}", max + 4)));
        assert_eq!(n.texts(C, &g).len(), max + 1);
    }
}
