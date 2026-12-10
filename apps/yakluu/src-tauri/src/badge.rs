//! The unread count on the Dock (macOS) or taskbar (Windows) icon.

use tauri::AppHandle;

/// What the badge shows for `count` unread messages: nothing, 1–9, or "9+".
pub fn badge_text(count: u32) -> Option<String> {
    match count {
        0 => None,
        1..=9 => Some(count.to_string()),
        _ => Some("9+".into()),
    }
}

/// Puts the unread count on the app icon, or clears it at 0.
#[tauri::command]
pub fn set_badge(app: AppHandle, count: u32) -> Result<(), String> {
    show(&app, badge_text(count)).map_err(|e| e.to_string())
}

#[cfg(target_os = "macos")]
fn show(app: &AppHandle, text: Option<String>) -> tauri::Result<()> {
    use tauri::Manager;
    match app.get_webview_window("main") {
        Some(w) => w.set_badge_label(text),
        None => Ok(()),
    }
}

/// Windows has no Dock-style label, so a small red circle is laid over the taskbar icon.
#[cfg(target_os = "windows")]
fn show(app: &AppHandle, text: Option<String>) -> tauri::Result<()> {
    use tauri::{image::Image, Manager};
    let Some(w) = app.get_webview_window("main") else {
        return Ok(());
    };
    let icon = match text.as_deref() {
        None => None,
        Some(t) => Some(Image::from_bytes(overlay_png(t))?),
    };
    w.set_overlay_icon(icon)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn show(_app: &AppHandle, _text: Option<String>) -> tauri::Result<()> {
    Ok(())
}

/// The pre-drawn 32×32 badge for a label from `badge_text`.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn overlay_png(text: &str) -> &'static [u8] {
    match text {
        "1" => include_bytes!("../icons/badge/1.png"),
        "2" => include_bytes!("../icons/badge/2.png"),
        "3" => include_bytes!("../icons/badge/3.png"),
        "4" => include_bytes!("../icons/badge/4.png"),
        "5" => include_bytes!("../icons/badge/5.png"),
        "6" => include_bytes!("../icons/badge/6.png"),
        "7" => include_bytes!("../icons/badge/7.png"),
        "8" => include_bytes!("../icons/badge/8.png"),
        "9" => include_bytes!("../icons/badge/9.png"),
        _ => include_bytes!("../icons/badge/9plus.png"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_text_caps_at_nine() {
        assert_eq!(badge_text(0), None);
        assert_eq!(badge_text(1).as_deref(), Some("1"));
        assert_eq!(badge_text(9).as_deref(), Some("9"));
        assert_eq!(badge_text(10).as_deref(), Some("9+"));
    }

    #[test]
    fn every_badge_has_a_png() {
        for n in 1..=12 {
            let png = overlay_png(&badge_text(n).unwrap());
            assert_eq!(&png[1..4], b"PNG");
        }
        assert_ne!(overlay_png("1"), overlay_png("9+"));
    }
}
