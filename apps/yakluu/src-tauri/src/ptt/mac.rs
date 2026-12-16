//! macOS: a listen-only event tap on its own thread. It only reads key codes
//! and flags (never the keyboard layout, which must happen on the main thread),
//! and never changes or drops an event, so the focused app still gets the key.

use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::JoinHandle;
use std::time::Duration;

use core_foundation::base::TCFType;
use core_foundation::mach_port::CFMachPortRef;
use core_foundation::runloop::{kCFRunLoopCommonModes, kCFRunLoopDefaultMode, CFRunLoop};
use core_graphics::event::{
    CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType,
    CallbackResult, EventField,
};

use super::keys::{mac_modifier_down, MouseButton, Tracker, Want};
use super::ListenError;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightListenEventAccess() -> bool;
    fn CGRequestListenEventAccess() -> bool;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
}

/// How long the listener thread runs its loop before checking whether to stop.
const CHECK_EVERY: Duration = Duration::from_millis(250);

pub struct Listener {
    run_loop: CFRunLoop,
    stopping: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        // The flag can't be missed, even if the loop isn't running yet; stop()
        // just makes a running loop notice now instead of within CHECK_EVERY.
        self.stopping.store(true, Ordering::Release);
        self.run_loop.stop();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn button(number: i64) -> Option<MouseButton> {
    match number {
        2 => Some(MouseButton::Middle),
        3 => Some(MouseButton::Back),
        4 => Some(MouseButton::Forward),
        _ => None,
    }
}

pub fn listen(want: Want, on_change: Box<dyn Fn(bool) + Send>) -> Result<Listener, ListenError> {
    // SAFETY: plain CoreGraphics calls with no arguments.
    if !unsafe { CGPreflightListenEventAccess() } {
        // Puts YaKluu in the Input Monitoring list (and asks, the first time).
        unsafe { CGRequestListenEventAccess() };
        return Err(ListenError::NeedsPermission);
    }
    let (tx, rx) = mpsc::channel::<Result<CFRunLoop, ListenError>>();
    let stopping = Arc::new(AtomicBool::new(false));
    let stop_seen = stopping.clone();
    let thread = std::thread::Builder::new()
        .name("ptt-listener".into())
        .spawn(move || {
            let tracker = std::sync::Mutex::new(Tracker::new(want));
            // The tap's own port, so the callback can switch it back on.
            let port: Arc<AtomicPtr<std::ffi::c_void>> = Arc::default();
            let port_in_cb = port.clone();
            let tap = CGEventTap::new(
                CGEventTapLocation::Session,
                CGEventTapPlacement::HeadInsertEventTap,
                CGEventTapOptions::ListenOnly,
                vec![
                    CGEventType::KeyDown,
                    CGEventType::KeyUp,
                    CGEventType::FlagsChanged,
                    CGEventType::OtherMouseDown,
                    CGEventType::OtherMouseUp,
                ],
                move |_, kind, event| {
                    let mut t = tracker.lock().expect("ptt tracker");
                    let code =
                        || event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;
                    let change = match kind {
                        CGEventType::KeyDown => t.key(code(), true),
                        CGEventType::KeyUp => t.key(code(), false),
                        CGEventType::FlagsChanged => {
                            let c = code();
                            mac_modifier_down(c, event.get_flags().bits()).and_then(|d| t.key(c, d))
                        }
                        CGEventType::OtherMouseDown | CGEventType::OtherMouseUp => {
                            let down = matches!(kind, CGEventType::OtherMouseDown);
                            button(
                                event
                                    .get_integer_value_field(EventField::MOUSE_EVENT_BUTTON_NUMBER),
                            )
                            .and_then(|b| t.mouse(b, down))
                        }
                        CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput => {
                            let p = port_in_cb.load(Ordering::Acquire);
                            if !p.is_null() {
                                // SAFETY: the port belongs to the tap, which outlives its callback.
                                unsafe { CGEventTapEnable(p as CFMachPortRef, true) };
                            }
                            None
                        }
                        _ => None,
                    };
                    if let Some(down) = change {
                        on_change(down);
                    }
                    CallbackResult::Keep
                },
            );
            let Ok(tap) = tap else {
                let _ = tx.send(Err(ListenError::NeedsPermission));
                return;
            };
            port.store(
                tap.mach_port().as_concrete_TypeRef() as *mut std::ffi::c_void,
                Ordering::Release,
            );
            let Ok(source) = tap.mach_port().create_runloop_source(0) else {
                let _ = tx.send(Err(ListenError::Failed("Couldn't start listening.".into())));
                return;
            };
            let run_loop = CFRunLoop::get_current();
            // SAFETY: a constant CoreFoundation string.
            run_loop.add_source(&source, unsafe { kCFRunLoopCommonModes });
            tap.enable();
            let _ = tx.send(Ok(run_loop));
            while !stop_seen.load(Ordering::Acquire) {
                // SAFETY: a constant CoreFoundation string.
                CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, CHECK_EVERY, false);
            }
            drop(tap);
        })
        .map_err(|e| ListenError::Failed(e.to_string()))?;
    let run_loop = rx
        .recv()
        .map_err(|_| ListenError::Failed("The listener stopped.".into()))??;
    Ok(Listener {
        run_loop,
        stopping,
        thread: Some(thread),
    })
}
