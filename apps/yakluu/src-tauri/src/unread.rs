//! Unread counts, kept by the computer so the desktop and paired phones agree.

use std::collections::HashMap;
use std::sync::Mutex;

use yakluu_core::model::Key;
use yakluu_core::store::{Store, StoreError};

/// Something that can be looking at a chat: this computer's window, or a paired phone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ViewerId {
    Desktop,
    Device(Key),
}

/// Which chat each viewer has on screen right now.
#[derive(Default)]
pub struct Viewers(Mutex<HashMap<ViewerId, Key>>);

impl Viewers {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<ViewerId, Key>> {
        self.0.lock().expect("viewers lock")
    }

    pub fn set(&self, viewer: ViewerId, contact: Option<Key>) {
        match contact {
            Some(c) => self.lock().insert(viewer, c),
            None => self.lock().remove(&viewer),
        };
    }

    pub fn of(&self, viewer: ViewerId) -> Option<Key> {
        self.lock().get(&viewer).copied()
    }

    /// True if anyone is looking at `contact`.
    pub fn is_viewed(&self, contact: &Key) -> bool {
        self.lock().values().any(|c| c == contact)
    }
}

/// A message arrived: the chat's new unread count, or None if someone is reading it.
pub fn on_arrived(
    store: &Store,
    viewers: &Viewers,
    contact: &Key,
) -> Result<Option<u32>, StoreError> {
    if viewers.is_viewed(contact) {
        return Ok(None);
    }
    store.bump_unread(contact).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOF: Key = [2; 32];
    const PAB: Key = [3; 32];
    const PHONE: Key = [9; 32];

    #[test]
    fn arrival_unread_unless_viewed() {
        let store = Store::open_in_memory(&[1; 32]).unwrap();
        let v = Viewers::default();
        assert_eq!(on_arrived(&store, &v, &SOF).unwrap(), Some(1));
        v.set(ViewerId::Desktop, Some(SOF));
        assert_eq!(on_arrived(&store, &v, &SOF).unwrap(), None);
        assert_eq!(on_arrived(&store, &v, &PAB).unwrap(), Some(1));
        v.set(ViewerId::Desktop, None);
        assert_eq!(on_arrived(&store, &v, &SOF).unwrap(), Some(2));
    }

    #[test]
    fn unread_shared_between_desktop_and_phone() {
        let store = Store::open_in_memory(&[1; 32]).unwrap();
        let v = Viewers::default();
        // The phone has the chat open; the desktop is elsewhere.
        v.set(ViewerId::Device(PHONE), Some(SOF));
        v.set(ViewerId::Desktop, Some(PAB));
        assert_eq!(on_arrived(&store, &v, &SOF).unwrap(), None);
        assert_eq!(v.of(ViewerId::Desktop), Some(PAB));
        // The phone goes away: arrivals count again.
        v.set(ViewerId::Device(PHONE), None);
        assert!(!v.is_viewed(&SOF));
        assert_eq!(on_arrived(&store, &v, &SOF).unwrap(), Some(1));
    }
}
