//! Push-to-talk: a listen-only global key and mouse listener. It runs only
//! while something needs it (Settings → Voice now, calls later).

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

pub mod keys;

#[cfg(target_os = "macos")]
#[path = "mac.rs"]
mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
mod platform;
#[cfg(not(any(target_os = "macos", windows)))]
#[path = "other.rs"]
mod platform;

#[derive(Debug, PartialEq, Eq)]
pub enum ListenError {
    /// macOS Input Monitoring isn't allowed (or went stale after an update).
    NeedsPermission,
    Unsupported,
    Failed(String),
}

#[derive(Serialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PttStatus {
    Listening,
    NeedsPermission,
    Unsupported,
}

#[derive(Serialize, Clone)]
struct PttState {
    down: bool,
}

/// The Settings test's listener, and the one a call uses.
#[derive(Default)]
pub struct Ptt {
    settings: Mutex<Option<platform::Listener>>,
    call: Mutex<Option<platform::Listener>>,
}

fn want_for(key: &str) -> Result<keys::Want, String> {
    let input = keys::lookup(key).ok_or("That key can't be used for push-to-talk.")?;
    Ok(match input {
        keys::Input::Key { mac, win_scan } => keys::Want::Key(if cfg!(target_os = "macos") {
            mac
        } else {
            win_scan
        }),
        keys::Input::Mouse(b) => keys::Want::Mouse(b),
    })
}

/// Listens for `key` during a call: each press and release goes to the call
/// (and to the page as `ptt-state`). `None` stops it.
pub fn call_ptt(
    app: &AppHandle,
    key: Option<&str>,
    on_change: Box<dyn Fn(bool) + Send + Sync>,
) -> Result<PttStatus, String> {
    let ptt = app.state::<Ptt>();
    let mut held = ptt.call.lock().map_err(|e| e.to_string())?;
    *held = None;
    let Some(key) = key else {
        return Ok(PttStatus::Listening);
    };
    let want = want_for(key)?;
    let app = app.clone();
    let both = Box::new(move |down: bool| {
        let _ = app.emit("ptt-state", PttState { down });
        on_change(down);
    });
    status(platform::listen(want, both).map(|l| *held = Some(l)))
}

fn status(result: Result<(), ListenError>) -> Result<PttStatus, String> {
    match result {
        Ok(()) => Ok(PttStatus::Listening),
        Err(ListenError::NeedsPermission) => Ok(PttStatus::NeedsPermission),
        Err(ListenError::Unsupported) => Ok(PttStatus::Unsupported),
        Err(ListenError::Failed(e)) => Err(e),
    }
}

/// Starts listening for `key` (a page key code, see `keys::lookup`), replacing
/// any earlier listener. Each press and release emits `ptt-state`.
#[tauri::command]
pub fn ptt_start(
    app: AppHandle,
    ptt: tauri::State<'_, Ptt>,
    key: String,
) -> Result<PttStatus, String> {
    let want = want_for(&key)?;
    let mut held = ptt.settings.lock().map_err(|e| e.to_string())?;
    *held = None; // Stop the old one first.
    let on_change = Box::new(move |down: bool| {
        let _ = app.emit("ptt-state", PttState { down });
    });
    status(platform::listen(want, on_change).map(|l| *held = Some(l)))
}

#[tauri::command]
pub fn ptt_stop(ptt: tauri::State<'_, Ptt>) {
    if let Ok(mut held) = ptt.settings.lock() {
        *held = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listener_results_become_statuses() {
        assert_eq!(status(Ok(())), Ok(PttStatus::Listening));
        assert_eq!(
            status(Err(ListenError::NeedsPermission)),
            Ok(PttStatus::NeedsPermission)
        );
        assert_eq!(
            status(Err(ListenError::Unsupported)),
            Ok(PttStatus::Unsupported)
        );
        assert!(status(Err(ListenError::Failed("x".into()))).is_err());
        assert_eq!(
            serde_json::to_value(PttStatus::NeedsPermission).unwrap(),
            "needs_permission"
        );
    }
}
