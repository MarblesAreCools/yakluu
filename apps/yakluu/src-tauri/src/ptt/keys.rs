//! Which key or mouse button is push-to-talk, as each system names it, and
//! whether it is held. Platform-neutral so it is tested everywhere.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Middle,
    Back,
    Forward,
}

/// A push-to-talk input: a key with its macOS key code (`kVK_*`) and Windows
/// scan code (set 1, plus 0x100 for extended keys), or a mouse button. Both
/// name the physical key, so the key the user pressed is the one we watch,
/// whatever the keyboard layout (Windows virtual keys move with the layout).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    Key { mac: u16, win_scan: u16 },
    Mouse(MouseButton),
}

/// The page's `KeyboardEvent.code` → (macOS key code, Windows scan code).
/// Not Caps Lock (it toggles), Escape (it cancels), F21+ (no Mac key) or
/// Numpad Enter (Windows reports it as Enter).
#[rustfmt::skip]
const KEYS: &[(&str, u16, u16)] = &[
    ("KeyA", 0, 0x001e), ("KeyB", 11, 0x0030), ("KeyC", 8, 0x002e), ("KeyD", 2, 0x0020),
    ("KeyE", 14, 0x0012), ("KeyF", 3, 0x0021), ("KeyG", 5, 0x0022), ("KeyH", 4, 0x0023),
    ("KeyI", 34, 0x0017), ("KeyJ", 38, 0x0024), ("KeyK", 40, 0x0025), ("KeyL", 37, 0x0026),
    ("KeyM", 46, 0x0032), ("KeyN", 45, 0x0031), ("KeyO", 31, 0x0018), ("KeyP", 35, 0x0019),
    ("KeyQ", 12, 0x0010), ("KeyR", 15, 0x0013), ("KeyS", 1, 0x001f), ("KeyT", 17, 0x0014),
    ("KeyU", 32, 0x0016), ("KeyV", 9, 0x002f), ("KeyW", 13, 0x0011), ("KeyX", 7, 0x002d),
    ("KeyY", 16, 0x0015), ("KeyZ", 6, 0x002c),
    ("Digit0", 29, 0x000b), ("Digit1", 18, 0x0002), ("Digit2", 19, 0x0003), ("Digit3", 20, 0x0004),
    ("Digit4", 21, 0x0005), ("Digit5", 23, 0x0006), ("Digit6", 22, 0x0007), ("Digit7", 26, 0x0008),
    ("Digit8", 28, 0x0009), ("Digit9", 25, 0x000a),
    ("F1", 122, 0x003b), ("F2", 120, 0x003c), ("F3", 99, 0x003d), ("F4", 118, 0x003e),
    ("F5", 96, 0x003f), ("F6", 97, 0x0040), ("F7", 98, 0x0041), ("F8", 100, 0x0042),
    ("F9", 101, 0x0043), ("F10", 109, 0x0044), ("F11", 103, 0x0057), ("F12", 111, 0x0058),
    ("F13", 105, 0x0064), ("F14", 107, 0x0065), ("F15", 113, 0x0066), ("F16", 106, 0x0067),
    ("F17", 64, 0x0068), ("F18", 79, 0x0069), ("F19", 80, 0x006a), ("F20", 90, 0x006b),
    ("ShiftLeft", 56, 0x002a), ("ShiftRight", 60, 0x0036),
    ("ControlLeft", 59, 0x001d), ("ControlRight", 62, 0x011d),
    ("AltLeft", 58, 0x0038), ("AltRight", 61, 0x0138),
    ("MetaLeft", 55, 0x015b), ("MetaRight", 54, 0x015c),
    ("Space", 49, 0x0039), ("Tab", 48, 0x000f), ("Enter", 36, 0x001c), ("Backspace", 51, 0x000e),
    ("Backquote", 50, 0x0029), ("Minus", 27, 0x000c), ("Equal", 24, 0x000d),
    ("BracketLeft", 33, 0x001a), ("BracketRight", 30, 0x001b), ("Backslash", 42, 0x002b),
    ("Semicolon", 41, 0x0027), ("Quote", 39, 0x0028), ("Comma", 43, 0x0033),
    ("Period", 47, 0x0034), ("Slash", 44, 0x0035),
    ("ArrowUp", 126, 0x0148), ("ArrowDown", 125, 0x0150), ("ArrowLeft", 123, 0x014b),
    ("ArrowRight", 124, 0x014d), ("Delete", 117, 0x0153), ("Home", 115, 0x0147),
    ("End", 119, 0x014f), ("PageUp", 116, 0x0149), ("PageDown", 121, 0x0151),
    ("Numpad0", 82, 0x0052), ("Numpad1", 83, 0x004f), ("Numpad2", 84, 0x0050),
    ("Numpad3", 85, 0x0051), ("Numpad4", 86, 0x004b), ("Numpad5", 87, 0x004c),
    ("Numpad6", 88, 0x004d), ("Numpad7", 89, 0x0047), ("Numpad8", 91, 0x0048),
    ("Numpad9", 92, 0x0049), ("NumpadAdd", 69, 0x004e), ("NumpadSubtract", 78, 0x004a),
    ("NumpadMultiply", 67, 0x0037), ("NumpadDivide", 75, 0x0135), ("NumpadDecimal", 65, 0x0053),
];

const MOUSE: &[(&str, MouseButton)] = &[
    ("MouseMiddle", MouseButton::Middle),
    ("MouseBack", MouseButton::Back),
    ("MouseForward", MouseButton::Forward),
];

pub fn lookup(code: &str) -> Option<Input> {
    KEYS.iter()
        .find(|(c, _, _)| *c == code)
        .map(|&(_, mac, win_scan)| Input::Key { mac, win_scan })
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

/// A Windows key as the table names it: its scan code, plus 0x100 when the
/// hook marks it extended (right Ctrl and Alt, arrows, the Windows keys…).
pub fn windows_key(scan_code: u32, extended: bool) -> u16 {
    (scan_code as u16) | if extended { 0x100 } else { 0 }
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
        // macOS key codes and Windows scan codes both name the physical key,
        // whatever the keyboard layout (0x100 marks an extended Windows key).
        let k = |c: &str| match lookup(c) {
            Some(Input::Key { mac, win_scan }) => (mac, win_scan),
            other => panic!("{c}: {other:?}"),
        };
        assert_eq!(k("KeyA"), (0, 0x1E));
        assert_eq!(k("KeyV"), (9, 0x2F));
        assert_eq!(k("Digit1"), (18, 0x02));
        assert_eq!(k("F13"), (105, 0x64));
        assert_eq!(k("ShiftLeft"), (56, 0x2A));
        assert_eq!(k("ShiftRight"), (60, 0x36));
        assert_eq!(k("ControlLeft"), (59, 0x1D));
        assert_eq!(k("ControlRight"), (62, 0x11D));
        assert_eq!(k("AltLeft"), (58, 0x38));
        assert_eq!(k("AltRight"), (61, 0x138));
        assert_eq!(k("MetaLeft"), (55, 0x15B));
        // The key left of 1: "`" in the US, "º" in Spain. Same key, same code.
        assert_eq!(k("Backquote"), (50, 0x29));
        assert_eq!(k("Space"), (49, 0x39));
        assert_eq!(k("Numpad8"), (91, 0x48));
        assert_eq!(k("ArrowUp"), (126, 0x148));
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
    fn windows_scan_code_with_extended_flag() {
        assert_eq!(windows_key(0x1D, false), 0x1D); // left Ctrl
        assert_eq!(windows_key(0x1D, true), 0x11D); // right Ctrl
                                                    // AltGr's fake left Ctrl arrives with scan code 0x21D: never left Ctrl.
        assert_ne!(windows_key(0x21D, false), 0x1D);
    }

    #[test]
    fn every_supported_key_has_distinct_codes() {
        let mut macs = std::collections::HashSet::new();
        let mut wins = std::collections::HashSet::new();
        let mut keys = 0;
        for code in supported() {
            if let Some(Input::Key { mac, win_scan }) = lookup(code) {
                assert!(macs.insert(mac), "mac code {mac} twice ({code})");
                assert!(
                    wins.insert(win_scan),
                    "win scan {win_scan:#x} twice ({code})"
                );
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
