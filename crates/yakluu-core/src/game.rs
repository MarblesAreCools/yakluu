//! Games in chats: which moves were made, not what they mean.
//!
//! A game hangs on a message. Move 0, by whoever wrote it, says which game it is
//! and who plays; everyone's own moves count from 1. The page knows the rules and
//! works out the same game on every computer.

use rusqlite::{params, OptionalExtension};

use crate::apply::{local_send_trimmed, queue, ApplyError};
use crate::model::{EventBody, Key, Message, MsgId};
use crate::store::{io, Store, StoreError};

/// Bytes in a move.
pub const MAX_MOVE: usize = 4000;
/// Moves by one person in one game.
pub const MAX_MOVES: u32 = 3000;
/// Notes waiting to go out to one person; more than that and they're stale.
const MAX_PLAYS: usize = 64;

pub(crate) const SCHEMA_V11: &str = "
CREATE TABLE IF NOT EXISTS game_moves (
    game BLOB NOT NULL, author BLOB NOT NULL, n INTEGER NOT NULL, data TEXT NOT NULL,
    PRIMARY KEY (game, author, n)) WITHOUT ROWID;
CREATE TRIGGER IF NOT EXISTS game_moves_follow_messages AFTER DELETE ON messages
    BEGIN DELETE FROM game_moves WHERE game = old.id; END;
PRAGMA user_version = 11;
";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    /// None if it's mine.
    pub author: Option<Key>,
    pub n: u32,
    pub data: String,
}

impl Store {
    /// False if that move is here already.
    pub(crate) fn add_move(&self, game: &MsgId, m: &Move) -> Result<bool, StoreError> {
        let author = m.author.as_ref().map_or(&[][..], |k| &k[..]);
        self.db()
            .execute(
                "INSERT OR IGNORE INTO game_moves (game, author, n, data) VALUES (?1, ?2, ?3, ?4)",
                params![&game[..], author, m.n, m.data],
            )
            .map(|n| n > 0)
            .map_err(io)
    }

    /// Every move in a game, each person's in order.
    pub fn moves(&self, game: &MsgId) -> Result<Vec<Move>, StoreError> {
        let db = self.db();
        let mut q = db
            .prepare("SELECT author, n, data FROM game_moves WHERE game = ?1 ORDER BY author, n")
            .map_err(io)?;
        let rows = q
            .query_map([&game[..]], |r| {
                let author: Vec<u8> = r.get(0)?;
                Ok(Move {
                    author: author.try_into().ok(),
                    n: r.get(1)?,
                    data: r.get(2)?,
                })
            })
            .map_err(io)?;
        rows.map(|r| r.map_err(io)).collect()
    }

    /// The games in a chat, newest first: how each began, and how many moves since.
    pub fn games(&self, chat: &Key) -> Result<Vec<(MsgId, String, u32)>, StoreError> {
        let db = self.db();
        let mut q = db
            .prepare(
                "SELECT m.id, g.data,
                        (SELECT count(*) FROM game_moves x WHERE x.game = m.id AND x.n > 0)
                 FROM messages m JOIN game_moves g ON g.game = m.id AND g.n = 0
                 WHERE m.contact = ?1 ORDER BY m.ts DESC, m.id DESC",
            )
            .map_err(io)?;
        let rows = q
            .query_map([&chat[..]], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(io)?;
        rows.map(|r| r.map_err(io)).collect()
    }

    /// What was said when the game on this message began. None if it's just a message.
    pub fn game_start(&self, m: &Message) -> Result<Option<String>, StoreError> {
        let author = m.from.or((!m.from_me).then_some(m.contact));
        let author = author.as_ref().map_or(&[][..], |k| &k[..]);
        self.db()
            .query_row(
                "SELECT data FROM game_moves WHERE game = ?1 AND author = ?2 AND n = 0",
                [&m.id[..], author],
                |r| r.get(0),
            )
            .optional()
            .map_err(io)
    }

    /// Queues a note about a fast game. It goes out if `to` is connected.
    pub(crate) fn put_play(&self, to: &Key, game: MsgId, data: String) {
        let mut all = self.plays.lock().expect("plays lock");
        let q = all.entry(*to).or_default();
        q.push_back((game, data));
        while q.len() > MAX_PLAYS {
            q.pop_front();
        }
    }

    pub(crate) fn take_plays(&self, to: &Key) -> Vec<(MsgId, String)> {
        let mut all = self.plays.lock().expect("plays lock");
        all.remove(to).map_or(vec![], |q| q.into())
    }

    /// The game's message, if `who` may play in it.
    pub(crate) fn game_with(&self, game: &MsgId, who: &Key) -> Result<Option<Message>, StoreError> {
        let Some(m) = self.message(game)? else {
            return Ok(None);
        };
        let ok = self.in_chat(&m.contact, who)? && self.game_start(&m)?.is_some();
        Ok(ok.then_some(m))
    }
}

fn check(n: u32, data: &str) -> Result<(), ApplyError> {
    if data.len() > MAX_MOVE || n > MAX_MOVES {
        return Err(ApplyError::Invalid);
    }
    Ok(())
}

/// Sends `text`, for apps that don't know games, and begins one on it. Also gives
/// the old messages dropped to stay within the limit.
pub fn local_start(
    store: &Store,
    chat: &Key,
    text: &str,
    start: &str,
) -> Result<(Message, Vec<MsgId>), ApplyError> {
    check(0, start)?;
    store.atomically(|| {
        let (m, removed) = local_send_trimmed(store, chat, text, None, vec![], None)?;
        put(store, &m, 0, start)?;
        Ok((m, removed))
    })
}

/// Makes my move number `n`, which must be my next one: another window or my phone
/// may have been first.
pub fn local_move(store: &Store, game: &MsgId, n: u32, data: &str) -> Result<Message, ApplyError> {
    check(n, data)?;
    let m = store.message(game)?.ok_or(ApplyError::NotFound)?;
    if store.game_start(&m)?.is_none() {
        return Err(ApplyError::NotFound);
    }
    let mine = store.moves(game)?;
    let last = mine.iter().filter(|x| x.author.is_none()).map(|x| x.n);
    if n != last.max().unwrap_or(0) + 1 {
        return Err(ApplyError::Invalid);
    }
    put(store, &m, n, data)?;
    Ok(m)
}

fn put(store: &Store, m: &Message, n: u32, data: &str) -> Result<(), ApplyError> {
    store.atomically(|| {
        let mv = Move {
            author: None,
            n,
            data: data.to_string(),
        };
        if !store.add_move(&m.id, &mv)? {
            return Err(ApplyError::Invalid);
        }
        let body = EventBody::Move {
            game: m.id,
            n,
            data: mv.data,
        };
        queue(store, &m.contact, body)
    })
}

/// Someone else's move on `m`. None if it's not one, or not news.
pub(crate) fn apply_move(
    store: &Store,
    m: &Message,
    author: &Key,
    n: u32,
    data: &str,
) -> Result<Option<Move>, ApplyError> {
    check(n, data)?;
    let starts = !m.from_me && m.from.unwrap_or(m.contact) == *author;
    let allowed = if n == 0 {
        starts
    } else {
        store.game_start(m)?.is_some()
    };
    let mv = Move {
        author: Some(*author),
        n,
        data: data.to_string(),
    };
    Ok((allowed && store.add_move(&m.id, &mv)?).then_some(mv))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::{apply_remote, local_delete, local_send};
    use crate::model::{Contact, Event};

    const SOFIA: Key = [1; 32];
    const PABLO: Key = [2; 32];

    fn store() -> Store {
        let s = Store::open_in_memory(&[7; 32]).unwrap();
        for key in [SOFIA, PABLO] {
            s.add_contact(&Contact {
                key,
                nickname: None,
                name: None,
                avatar: None,
                added_at: 0,
            })
            .unwrap();
        }
        s
    }

    fn event(id: u8, body: EventBody) -> Event {
        Event {
            id: [id; 16],
            ts: 1,
            body,
        }
    }

    fn mv(id: u8, game: MsgId, n: u32, data: &str) -> Event {
        let data = data.to_string();
        event(id, EventBody::Move { game, n, data })
    }

    fn msg(id: u8) -> Event {
        event(
            id,
            EventBody::Msg {
                id: [id; 16],
                body: "🎮 Chess".into(),
                reply_to: None,
                attachments: vec![],
                preview: None,
                emojis: vec![],
            },
        )
    }

    #[test]
    fn a_game_of_mine() {
        let s = store();
        let (m, _) = local_start(&s, &SOFIA, "🎮 Chess", "{}").unwrap();
        assert_eq!(s.game_start(&m).unwrap().as_deref(), Some("{}"));
        assert!(local_move(&s, &m.id, 2, "x").is_err(), "one is missing");
        local_move(&s, &m.id, 1, "e4").unwrap();
        assert!(local_move(&s, &m.id, 1, "d4").is_err(), "made already");
        let sent = s.pending(&SOFIA).unwrap();
        assert!(matches!(&sent[1].body, EventBody::Move { n: 0, .. }));
        assert!(matches!(&sent[2].body, EventBody::Move { n: 1, data, .. } if data == "e4"));
        // Hers, once and only in this chat.
        let hers = apply_remote(&s, &SOFIA, &mv(9, m.id, 1, "e5")).unwrap();
        assert_eq!(hers.moves.len(), 1);
        assert!(apply_remote(&s, &SOFIA, &mv(8, m.id, 1, "c5"))
            .unwrap()
            .moves
            .is_empty());
        assert!(apply_remote(&s, &PABLO, &mv(7, m.id, 1, "a5"))
            .unwrap()
            .moves
            .is_empty());
        let all: Vec<_> = s
            .moves(&m.id)
            .unwrap()
            .into_iter()
            .map(|x| x.data)
            .collect();
        assert_eq!(all, ["{}", "e4", "e5"]);
        assert_eq!(s.games(&SOFIA).unwrap(), [(m.id, "{}".into(), 2)]);
        assert!(s.games(&PABLO).unwrap().is_empty());
        // Gone with its message, sent or not.
        local_delete(&s, &m.id).unwrap();
        assert!(s.moves(&m.id).unwrap().is_empty());
        assert_eq!(s.pending(&SOFIA).unwrap().len(), 1);
    }

    #[test]
    fn a_game_of_theirs() {
        let s = store();
        let id = [5; 16];
        apply_remote(&s, &SOFIA, &msg(5)).unwrap();
        assert!(apply_remote(&s, &SOFIA, &mv(6, id, 1, "e4"))
            .unwrap()
            .moves
            .is_empty());
        assert!(local_move(&s, &id, 1, "e4").is_err(), "not a game yet");
        let began = apply_remote(&s, &SOFIA, &mv(7, id, 0, "{}")).unwrap();
        assert_eq!((began.changed, began.moves.len()), (vec![id], 1));
        local_move(&s, &id, 1, "e4").unwrap();
        let long = "x".repeat(MAX_MOVE + 1);
        assert!(apply_remote(&s, &SOFIA, &mv(8, id, 1, &long)).is_err());
        assert!(apply_remote(&s, &SOFIA, &mv(9, id, MAX_MOVES + 1, "")).is_err());
    }

    #[test]
    fn nobody_makes_a_game_of_what_i_said() {
        let s = store();
        let m = local_send(&s, &SOFIA, "hello", None, vec![]).unwrap();
        assert!(apply_remote(&s, &SOFIA, &mv(6, m.id, 0, "{}"))
            .unwrap()
            .is_empty());
        assert_eq!(s.game_start(&m).unwrap(), None);
    }

    #[test]
    fn stale_notes_are_dropped() {
        let s = store();
        for n in 0..100 {
            s.put_play(&SOFIA, [1; 16], n.to_string());
        }
        let left = s.take_plays(&SOFIA);
        assert_eq!((left.len(), left[63].1.as_str()), (64, "99"));
        assert!(s.take_plays(&SOFIA).is_empty());
    }
}
