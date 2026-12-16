//! Which key or mouse button is push-to-talk, as each system names it, and
//! whether it is held. Platform-neutral so it is tested everywhere.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Middle,
    Back,
    Forward,
}

/// A push-to-talk input: a key with its macOS (`kVK_*`) and Windows (`VK_*`)
/// codes, or a mouse button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Key { mac: u16, win: u16 },
    Mouse(MouseButton),
}

/// The page's `KeyboardEvent.code` → (macOS keycode, Windows virtual key).
/// Not Caps Lock (it toggles), Escape (it cancels), F21+ (no Mac key) or
/// Numpad Enter (Windows reports it as Enter).
#[rustfmt::skip]
const KEYS: &[(&str, u16, u16)] = &[
    ("KeyA", 0, 0x41), ("KeyB", 11, 0x42), ("KeyC", 8, 0x43), ("KeyD", 2, 0x44),
    ("KeyE", 14, 0x45), ("KeyF", 3, 0x46), ("KeyG", 5, 0x47), ("KeyH", 4, 0x48),
    ("KeyI", 34, 0x49), ("KeyJ", 38, 0x4A), ("KeyK", 40, 0x4B), ("KeyL", 37, 0x4C),
    ("KeyM", 46, 0x4D), ("KeyN", 45, 0x4E), ("KeyO", 31, 0x4F), ("KeyP", 35, 0x50),
    ("KeyQ", 12, 0x51), ("KeyR", 15, 0x52), ("KeyS", 1, 0x53), ("KeyT", 17, 0x54),
    ("KeyU", 32, 0x55), ("KeyV", 9, 0x56), ("KeyW", 13, 0x57), ("KeyX", 7, 0x58),
    ("KeyY", 16, 0x59), ("KeyZ", 6, 0x5A),
    ("Digit0", 29, 0x30), ("Digit1", 18, 0x31), ("Digit2", 19, 0x32), ("Digit3", 20, 0x33),
    ("Digit4", 21, 0x34), ("Digit5", 23, 0x35), ("Digit6", 22, 0x36), ("Digit7", 26, 0x37),
    ("Digit8", 28, 0x38), ("Digit9", 25, 0x39),
    ("F1", 122, 0x70), ("F2", 120, 0x71), ("F3", 99, 0x72), ("F4", 118, 0x73),
    ("F5", 96, 0x74), ("F6", 97, 0x75), ("F7", 98, 0x76), ("F8", 100, 0x77),
    ("F9", 101, 0x78), ("F10", 109, 0x79), ("F11", 103, 0x7A), ("F12", 111, 0x7B),
    ("F13", 105, 0x7C), ("F14", 107, 0x7D), ("F15", 113, 0x7E), ("F16", 106, 0x7F),
    ("F17", 64, 0x80), ("F18", 79, 0x81), ("F19", 80, 0x82), ("F20", 90, 0x83),
    ("ShiftLeft", 56, 0xA0), ("ShiftRight", 60, 0xA1),
    ("ControlLeft", 59, 0xA2), ("ControlRight", 62, 0xA3),
    ("AltLeft", 58, 0xA4), ("AltRight", 61, 0xA5),
    ("MetaLeft", 55, 0x5B), ("MetaRight", 54, 0x5C),
    ("Space", 49, 0x20), ("Tab", 48, 0x09), ("Enter", 36, 0x0D), ("Backspace", 51, 0x08),
    ("Backquote", 50, 0xC0), ("Minus", 27, 0xBD), ("Equal", 24, 0xBB),
    ("BracketLeft", 33, 0xDB), ("BracketRight", 30, 0xDD), ("Backslash", 42, 0xDC),
    ("Semicolon", 41, 0xBA), ("Quote", 39, 0xDE), ("Comma", 43, 0xBC),
    ("Period", 47, 0xBE), ("Slash", 44, 0xBF),
    ("ArrowUp", 126, 0x26), ("ArrowDown", 125, 0x28), ("ArrowLeft", 123, 0x25),
    ("ArrowRight", 124, 0x27), ("Delete", 117, 0x2E), ("Home", 115, 0x24),
    ("End", 119, 0x23), ("PageUp", 116, 0x21), ("PageDown", 121, 0x22),
    ("Numpad0", 82, 0x60), ("Numpad1", 83, 0x61), ("Numpad2", 84, 0x62),
    ("Numpad3", 85, 0x63), ("Numpad4", 86, 0x64), ("Numpad5", 87, 0x65),
    ("Numpad6", 88, 0x66), ("Numpad7", 89, 0x67), ("Numpad8", 91, 0x68),
    ("Numpad9", 92, 0x69), ("NumpadAdd", 69, 0x6B), ("NumpadSubtract", 78, 0x6D),
    ("NumpadMultiply", 67, 0x6A), ("NumpadDivide", 75, 0x6F), ("NumpadDecimal", 65, 0x6E),
];

const MOUSE: &[(&str, MouseButton)] = &[
    ("MouseMiddle", MouseButton::Middle),
    ("MouseBack", MouseButton::Back),
    ("MouseForward", MouseButton::Forward),
];

pub fn lookup(code: &str) -> Option<Input> {
    KEYS.iter()
        .find(|(c, _, _)| *c == code)
        .map(|&(_, mac, win)| Input::Key { mac, win })
        .or_else(|| {
            MOUSE
                .iter()
                .find(|(c, _)| *c == code)
                .map(|&(_, b)| Input::Mouse(b))
        })
}

/// Every name `lookup` knows.
#[cfg(test)]
fn supported() -> impl Iterator<Item = &'static str> {
    KEYS.iter().map(|k| k.0).chain(MOUSE.iter().map(|m| m.0))
}

/// The input to watch, in this system's own codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Key(u16),
    Mouse(MouseButton),
}

/// Turns raw key and button events into "held" / "released" changes.
pub struct Tracker {
    want: Want,
    held: bool,
}

impl Tracker {
    pub fn new(want: Want) -> Self {
        Self { want, held: false }
    }

    pub fn key(&mut self, code: u16, down: bool) -> Option<bool> {
        if self.want == Want::Key(code) {
            self.set(down)
        } else {
            None
        }
    }

    pub fn mouse(&mut self, button: MouseButton, down: bool) -> Option<bool> {
        if self.want == Want::Mouse(button) {
            self.set(down)
        } else {
            None
        }
    }

    fn set(&mut self, down: bool) -> Option<bool> {
        (self.held != down).then(|| {
            self.held = down;
            down
        })
    }
}

/// macOS reports modifier keys as "flags changed": whether this side's key
/// is now held, from the device-dependent flag bits.
pub fn mac_modifier_down(keycode: u16, flags: u64) -> Option<bool> {
    let bit = match keycode {
        59 => 0x1,    // left control
        56 => 0x2,    // left shift
        60 => 0x4,    // right shift
        55 => 0x8,    // left command
        54 => 0x10,   // right command
        58 => 0x20,   // left option
        61 => 0x40,   // right option
        62 => 0x2000, // right control
        _ => return None,
    };
    Some(flags & bit != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_map_to_both_systems() {
        let k = |c: &str| match lookup(c) {
            Some(Input::Key { mac, win }) => (mac, win),
            other => panic!("{c}: {other:?}"),
        };
        assert_eq!(k("KeyA"), (0, 0x41));
        assert_eq!(k("KeyV"), (9, 0x56));
        assert_eq!(k("Digit1"), (18, 0x31));
        assert_eq!(k("F13"), (105, 0x7C));
        assert_eq!(k("ShiftLeft"), (56, 0xA0));
        assert_eq!(k("ShiftRight"), (60, 0xA1));
        assert_eq!(k("ControlLeft"), (59, 0xA2));
        assert_eq!(k("AltLeft"), (58, 0xA4));
        assert_eq!(k("MetaLeft"), (55, 0x5B));
        assert_eq!(k("Backquote"), (50, 0xC0));
        assert_eq!(k("Space"), (49, 0x20));
        assert_eq!(k("Numpad0"), (82, 0x60));
        assert_eq!(lookup("MouseBack"), Some(Input::Mouse(MouseButton::Back)));
        assert_eq!(
            lookup("MouseForward"),
            Some(Input::Mouse(MouseButton::Forward))
        );
        assert_eq!(
            lookup("MouseMiddle"),
            Some(Input::Mouse(MouseButton::Middle))
        );
        for bad in ["CapsLock", "Escape", "F21", "", "Fn", "MouseLeft"] {
            assert_eq!(lookup(bad), None, "{bad}");
        }
    }

    #[test]
    fn every_supported_key_has_distinct_codes() {
        let mut macs = std::collections::HashSet::new();
        let mut wins = std::collections::HashSet::new();
        let mut keys = 0;
        for code in supported() {
            if let Some(Input::Key { mac, win }) = lookup(code) {
                assert!(macs.insert(mac), "mac code {mac} twice ({code})");
                assert!(wins.insert(win), "win code {win} twice ({code})");
                keys += 1;
            }
        }
        // Letters, digits, F1–F20, 8 modifiers, punctuation, navigation, numpad.
        assert!(keys >= 26 + 10 + 20 + 8 + 30, "{keys}");
    }

    #[test]
    fn tracker_reports_changes_only() {
        let mut t = Tracker::new(Want::Key(9));
        assert_eq!(t.key(9, true), Some(true));
        assert_eq!(t.key(9, true), None); // auto-repeat
        assert_eq!(t.key(10, true), None); // another key
        assert_eq!(t.key(9, false), Some(false));
        assert_eq!(t.key(9, false), None);
        let mut m = Tracker::new(Want::Mouse(MouseButton::Back));
        assert_eq!(m.mouse(MouseButton::Forward, true), None);
        assert_eq!(m.mouse(MouseButton::Back, true), Some(true));
        assert_eq!(m.key(9, true), None);
        assert_eq!(m.mouse(MouseButton::Back, false), Some(false));
    }

    #[test]
    fn mac_sided_modifiers() {
        assert_eq!(mac_modifier_down(56, 0x2), Some(true));
        assert_eq!(mac_modifier_down(56, 0x4), Some(false)); // only right shift held
        assert_eq!(mac_modifier_down(60, 0x4), Some(true));
        assert_eq!(mac_modifier_down(62, 0x2000), Some(true));
        assert_eq!(mac_modifier_down(59, 0x2000), Some(false));
        assert_eq!(mac_modifier_down(54, 0x10), Some(true));
        assert_eq!(mac_modifier_down(61, 0x40), Some(true));
        assert_eq!(mac_modifier_down(9, 0x2), None);
    }
}
