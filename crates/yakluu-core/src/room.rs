//! Files that wait because a disk is full: here, or on a contact's computer.
//!
//! Kept only while the app runs: whether there's room is looked up anyway, and
//! a contact says so again in the next session.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::files::Lane;
use crate::model::Key;
use crate::store::Store;

/// Downloads always leave this much of the disk free, so messages and
/// everything else on the computer can still be saved.
pub const DISK_SPARE: u64 = 500 * 1024 * 1024;

/// A file there's no room for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NoRoom {
    pub id: [u8; 16],
    pub size: u64,
    /// It's from the contact, who isn't just passing it on in a group.
    pub theirs: bool,
}

/// What waits for room here, from everyone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Held {
    pub ids: Vec<[u8; 16]>,
    pub bytes: u64,
}

#[derive(Default)]
pub(crate) struct Rooms {
    here: HashMap<(Key, Lane), Vec<NoRoom>>,
    /// Whose disk is too full for something of mine.
    full: HashSet<Key>,
}

impl Store {
    fn rooms(&self) -> std::sync::MutexGuard<'_, Rooms> {
        self.rooms.lock().expect("rooms lock")
    }

    /// True if that's news.
    pub(crate) fn set_held(&self, contact: &Key, lane: Lane, files: Vec<NoRoom>) -> bool {
        let mut r = self.rooms();
        let key = (*contact, lane);
        if r.here.get(&key).map_or(&[][..], |v| v) == files {
            return false;
        }
        r.here.insert(key, files);
        true
    }

    /// What there's no room for here. None while there's room for everything.
    pub fn held(&self) -> Option<Held> {
        let r = self.rooms();
        // A group's file can be on more than one list.
        let all: BTreeMap<_, _> = r.here.values().flatten().map(|f| (f.id, f.size)).collect();
        (!all.is_empty()).then(|| Held {
            bytes: all.values().sum(),
            ids: all.into_keys().collect(),
        })
    }

    /// Whether to tell `contact` that something of theirs waits for room here.
    pub(crate) fn holds_from(&self, contact: &Key) -> bool {
        let r = self.rooms();
        let mut lists = r.here.iter().filter(|((k, _), _)| k == contact);
        lists.any(|(_, files)| files.iter().any(|f| f.theirs))
    }

    /// Nothing from `contact` waits any more. True if that's news.
    pub(crate) fn forget_held(&self, contact: &Key) -> bool {
        let mut r = self.rooms();
        let before: usize = r.here.values().map(Vec::len).sum();
        r.here.retain(|(k, _), _| k != contact);
        before != r.here.values().map(Vec::len).sum::<usize>()
    }

    /// True if that's news.
    pub(crate) fn set_their_disk(&self, contact: &Key, full: bool) -> bool {
        let mut r = self.rooms();
        if full {
            r.full.insert(*contact)
        } else {
            r.full.remove(contact)
        }
    }

    /// Something of mine waits because `contact`'s disk is full.
    pub fn their_disk_full(&self, contact: &Key) -> bool {
        self.rooms().full.contains(contact)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_groups_file_counts_once_and_only_its_sender_hears() {
        let s = Store::open_in_memory(&[7; 32]).unwrap();
        let (author, other) = ([1; 32], [2; 32]);
        let file = |theirs| NoRoom {
            id: [9; 16],
            size: 10,
            theirs,
        };
        assert!(!s.set_held(&author, Lane::Chat, vec![]));
        assert!(s.set_held(&author, Lane::Chat, vec![file(true)]));
        assert!(!s.set_held(&author, Lane::Chat, vec![file(true)]));
        assert!(s.set_held(&other, Lane::Chat, vec![file(false)]));
        let one = Held {
            ids: vec![[9; 16]],
            bytes: 10,
        };
        assert_eq!(s.held(), Some(one));
        assert!(s.holds_from(&author) && !s.holds_from(&other));
        assert!(s.set_held(&author, Lane::Chat, vec![]));
        assert!(s.set_held(&other, Lane::Chat, vec![]));
        assert_eq!(s.held(), None);
    }

    #[test]
    fn nothing_waits_from_someone_removed() {
        let s = Store::open_in_memory(&[1; 32]).unwrap();
        let file = NoRoom {
            id: [1; 16],
            size: 5,
            theirs: true,
        };
        s.set_held(&[2; 32], Lane::Vault, vec![file]);
        assert!(s.forget_held(&[2; 32]));
        assert_eq!(s.held(), None);
        assert!(!s.forget_held(&[2; 32]), "no news");
    }
}
