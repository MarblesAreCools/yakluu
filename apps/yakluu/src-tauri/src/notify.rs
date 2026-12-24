//! Desktop notifications for new messages. Never includes message text.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use yakluu_core::messenger::UiEvent;
use yakluu_core::{Key, MsgId};

use crate::core::Running;

const REMEMBER: usize = 2000;
/// After notifying about a contact, stay quiet about them this long, so a
/// backlog arriving at once is one notification, not forty.
pub const QUIET: Duration = Duration::from_secs(8);

const DISK_QUIET: Duration = Duration::from_secs(3600);

/// The notification text for a new message from `name`.
pub fn notification_body(name: &str) -> String {
    format!("New message from {name}")
}

pub fn incoming_call_body(name: &str) -> String {
    format!("Incoming call from {name}")
}

pub fn missed_call_body(name: &str) -> String {
    format!("Missed call from {name}")
}

/// Shows an OS notification with just `body`.
pub fn show(app: &AppHandle, body: &str) {
    show_with(app, body, None);
}

/// The incoming-call notification's sound: a macOS system sound, so the ring is
/// heard even when the page can't play its own. Windows toasts already sound.
pub fn ring_sound() -> Option<&'static str> {
    cfg!(target_os = "macos").then_some("Glass")
}

/// Shows the "Incoming call from …" notification, with a sound.
pub fn show_ring(app: &AppHandle, body: &str) {
    show_with(app, body, ring_sound());
}

fn show_with(app: &AppHandle, body: &str, sound: Option<&str>) {
    let mut n = app.notification().builder().title("YaKluu").body(body);
    if let Some(sound) = sound {
        n = n.sound(sound);
    }
    let _ = n.show();
}

#[derive(Default)]
pub struct Notifier {
    seen: HashSet<MsgId>,
    order: VecDeque<MsgId>,
    last: HashMap<Key, Instant>,
    /// Files wait because my disk is full, and when that was last said.
    disk: (bool, Option<Instant>),
}

impl Notifier {
    /// The sender, the first time a message arrives. Edits, reactions, pins
    /// and restored messages never count.
    pub fn arrived(&mut self, ev: &UiEvent) -> Option<Key> {
        // New files in the vault notify like a message: the chat has a line about them.
        let UiEvent::Arrived { contact, id } = ev else {
            return crate::core::arrival(ev);
        };
        if !self.seen.insert(*id) {
            return None;
        }
        self.order.push_back(*id);
        if self.order.len() > REMEMBER {
            if let Some(old) = self.order.pop_front() {
                self.seen.remove(&old);
            }
        }
        Some(*contact)
    }

    /// Whether to say that the disk is full: when files begin to wait for it,
    /// and not over and over while it goes up and down.
    pub fn disk(&mut self, waiting: bool, now: Instant) -> bool {
        let began = waiting && !self.disk.0;
        self.disk.0 = waiting;
        let quiet = |t: Instant| now.duration_since(t) >= DISK_QUIET;
        if !began || !self.disk.1.is_none_or(quiet) {
            return false;
        }
        self.disk.1 = Some(now);
        true
    }

    /// Whether to notify about a message from `contact` now. The chat you're
    /// looking at stays quiet; other chats, or any chat while the window is in
    /// the background, notify at most once per `QUIET`.
    pub fn should_show(
        &mut self,
        contact: Key,
        now: Instant,
        viewing: Option<Key>,
        focused: bool,
    ) -> bool {
        if focused && viewing == Some(contact) {
            return false;
        }
        if self
            .last
            .get(&contact)
            .is_some_and(|t| now.duration_since(*t) < QUIET)
        {
            return false;
        }
        self.last.insert(contact, now);
        true
    }

    pub fn on_event(
        &mut self,
        app: &AppHandle,
        running: &Running,
        viewing: Option<Key>,
        ev: &UiEvent,
    ) {
        if matches!(ev, UiEvent::Disk) {
            let waiting = running.store.held().is_some();
            if self.disk(waiting, Instant::now()) {
                show(app, crate::disk::DISK_NOTICE);
            }
            return;
        }
        let Some(contact) = self.arrived(ev) else {
            return;
        };
        let focused = app
            .get_webview_window("main")
            .is_some_and(|w| w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false));
        if !self.should_show(contact, Instant::now(), viewing, focused) {
            return;
        }
        let name = crate::groups::arrival_name(&running.store, ev);
        let _ = app
            .notification()
            .builder()
            .title("YaKluu")
            .body(notification_body(&name))
            .show();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use yakluu_core::{Message, MessageStatus};

    fn arrived(id: u8) -> UiEvent {
        UiEvent::Arrived {
            contact: [1; 32],
            id: [id; 16],
        }
    }

    #[test]
    fn a_full_disk_is_said_once() {
        let mut n = Notifier::default();
        let t = Instant::now();
        let min = |m: u64| t + Duration::from_secs(m * 60);
        assert!(!n.disk(false, t));
        assert!(n.disk(true, t));
        assert!(!n.disk(true, min(1)));
        // It went up and down.
        assert!(!n.disk(false, min(2)));
        assert!(!n.disk(true, min(3)));
        assert!(!n.disk(false, min(70)));
        assert!(n.disk(true, min(71)));
    }

    #[test]
    fn incoming_call_rings_on_a_mac() {
        // macOS notifications are silent unless given a sound; Windows toasts
        // already play the default one.
        if cfg!(target_os = "macos") {
            assert_eq!(ring_sound(), Some("Glass"));
        } else {
            assert_eq!(ring_sound(), None);
        }
    }

    #[test]
    fn call_bodies_say_only_the_name() {
        assert_eq!(incoming_call_body("Sofía"), "Incoming call from Sofía");
        assert_eq!(missed_call_body("Sofía"), "Missed call from Sofía");
    }

    #[test]
    fn notification_never_has_message_text() {
        assert_eq!(notification_body("Lucía"), "New message from Lucía");
    }

    #[test]
    fn only_arrivals_notify_once() {
        let mut n = Notifier::default();
        assert_eq!(n.arrived(&arrived(1)), Some([1; 32]));
        assert_eq!(n.arrived(&arrived(1)), None);
        // A reaction or pin on an old message comes as a plain Message event.
        let changed = UiEvent::Message(Message {
            id: [2; 16],
            contact: [1; 32],
            from_me: false,
            ts: 0,
            body: "secret text".into(),
            reply_to: None,
            edited: false,
            deleted: false,
            pinned: true,
            pin_ts: 0,
            grace_until: None,
            status: MessageStatus::Received,
            reactions: vec![],
            attachments: vec![],
            preview: None,
            emojis: vec![],
            from: None,
            others: vec![],
        });
        assert_eq!(n.arrived(&changed), None);
    }

    #[test]
    fn a_burst_from_one_contact_notifies_once() {
        let mut n = Notifier::default();
        let t = Instant::now();
        let (a, b) = ([1; 32], [2; 32]);
        assert!(n.should_show(a, t, None, false));
        assert!(!n.should_show(a, t + Duration::from_secs(1), None, false));
        // Someone else still gets through.
        assert!(n.should_show(b, t + Duration::from_secs(1), None, false));
        assert!(n.should_show(a, t + QUIET + Duration::from_millis(1), None, false));
    }

    #[test]
    fn only_the_chat_on_screen_is_muted() {
        let mut n = Notifier::default();
        let t = Instant::now();
        let (a, b) = ([1; 32], [2; 32]);
        // Looking at A: A is silent, B still notifies.
        assert!(!n.should_show(a, t, Some(a), true));
        assert!(n.should_show(b, t, Some(a), true));
        // Window in the background: A notifies even though it's selected.
        assert!(n.should_show(a, t, Some(a), false));
    }
}
