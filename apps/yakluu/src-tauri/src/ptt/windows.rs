//! Windows: low-level keyboard and mouse hooks on their own thread. Each hook
//! only looks, then always passes the event on with `CallNextHookEx`, so the
//! focused app (a game) still gets it.

use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PostThreadMessageW, SetWindowsHookExW,
    TranslateMessage, UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG,
    MSLLHOOKSTRUCT, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

use super::keys::{windows_key, MouseButton, Tracker, Want};
use super::ListenError;

struct State {
    tracker: Tracker,
    on_change: Box<dyn Fn(bool) + Send>,
}

thread_local! {
    // The hooks run on the thread that installed them: this one.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn report(change: impl FnOnce(&mut Tracker) -> Option<bool>) {
    STATE.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            if let Some(down) = change(&mut s.tracker) {
                (s.on_change)(down);
            }
        }
    });
}

unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for WH_KEYBOARD_LL, lparam points to a KBDLLHOOKSTRUCT.
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        let down = match wparam as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
            WM_KEYUP | WM_SYSKEYUP => Some(false),
            _ => None,
        };
        if let Some(down) = down {
            // The physical key, not the layout's virtual key: "º" in Spain is
            // the same key as "`" in the US.
            let key = windows_key(info.scanCode, info.flags & LLKHF_EXTENDED != 0);
            report(|t| t.key(key, down));
        }
    }
    // SAFETY: always hand the event on, untouched.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: for WH_MOUSE_LL, lparam points to an MSLLHOOKSTRUCT.
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        let side = || match (info.mouseData >> 16) & 0xFFFF {
            1 => Some(MouseButton::Back),
            2 => Some(MouseButton::Forward),
            _ => None,
        };
        let event = match wparam as u32 {
            WM_MBUTTONDOWN => Some((MouseButton::Middle, true)),
            WM_MBUTTONUP => Some((MouseButton::Middle, false)),
            WM_XBUTTONDOWN => side().map(|b| (b, true)),
            WM_XBUTTONUP => side().map(|b| (b, false)),
            _ => None,
        };
        if let Some((b, down)) = event {
            report(|t| t.mouse(b, down));
        }
    }
    // SAFETY: always hand the event on, untouched.
    unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) }
}

pub struct Listener {
    thread_id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: asks the hook thread's message loop to end.
        unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

pub fn listen(want: Want, on_change: Box<dyn Fn(bool) + Send>) -> Result<Listener, ListenError> {
    let (tx, rx) = mpsc::channel::<Result<u32, ListenError>>();
    let thread = std::thread::Builder::new()
        .name("ptt-listener".into())
        .spawn(move || {
            STATE.with(|s| {
                *s.borrow_mut() = Some(State {
                    tracker: Tracker::new(want),
                    on_change,
                })
            });
            // SAFETY: standard hook setup on this thread; undone below.
            let module = unsafe { GetModuleHandleW(std::ptr::null()) };
            let kb = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0) };
            let ms = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), module, 0) };
            if kb.is_null() || ms.is_null() {
                unsafe {
                    if !kb.is_null() {
                        UnhookWindowsHookEx(kb);
                    }
                    if !ms.is_null() {
                        UnhookWindowsHookEx(ms);
                    }
                }
                let _ = tx.send(Err(ListenError::Failed("Couldn't start listening.".into())));
                return;
            }
            let _ = tx.send(Ok(unsafe { GetCurrentThreadId() }));
            // SAFETY: a plain message loop; hooks need one to be called.
            let mut msg: MSG = unsafe { std::mem::zeroed() };
            while unsafe { GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) } > 0 {
                unsafe {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            unsafe {
                UnhookWindowsHookEx(kb);
                UnhookWindowsHookEx(ms);
            }
        })
        .map_err(|e| ListenError::Failed(e.to_string()))?;
    let thread_id = rx
        .recv()
        .map_err(|_| ListenError::Failed("The listener stopped.".into()))??;
    Ok(Listener {
        thread_id,
        thread: Some(thread),
    })
}
