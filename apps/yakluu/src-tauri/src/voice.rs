//! Settings → Voice: stored choices, the Opus mic test, and the microphone permission.

use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::webview::{PermissionKind, PermissionResponse};

use crate::core::AppCore;

pub const VOICE_SETTING: &str = "voice";
const MAX_DEVICE_ID: usize = 256;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum InputMode {
    #[default]
    Open,
    Ptt,
}

/// Settings → Voice → Screen share quality.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ScreenQuality {
    #[default]
    #[serde(rename = "1080p60")]
    Hd1080p60,
    #[serde(rename = "720p30")]
    Hd720p30,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct VoiceSettings {
    pub mode: InputMode,
    pub ptt_key: Option<String>,
    pub mic: Option<String>,
    pub speaker: Option<String>,
    #[serde(default)]
    pub screen_quality: ScreenQuality,
}

/// What's stored, or the defaults when nothing (or nothing readable) is.
pub fn parse_settings(stored: Option<&str>) -> VoiceSettings {
    stored
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default()
}

/// The call mic's push-to-talk gate for these settings: closed (`Some(false)`)
/// until the key goes down in push-to-talk mode, otherwise open (`None`).
/// Kept set between calls too, so a call never starts with the mic open.
pub fn call_ptt_gate(s: &VoiceSettings) -> Option<bool> {
    (s.mode == InputMode::Ptt && s.ptt_key.is_some()).then_some(false)
}

/// The stored voice settings.
pub fn stored_settings(core: &AppCore) -> VoiceSettings {
    let stored = core
        .running()
        .ok()
        .and_then(|r| r.store.setting(VOICE_SETTING).ok().flatten());
    parse_settings(stored.as_deref())
}

pub fn check_settings(s: &VoiceSettings) -> Result<(), String> {
    for id in [&s.mic, &s.speaker].into_iter().flatten() {
        if id.len() > MAX_DEVICE_ID {
            return Err("That device name is too long.".into());
        }
    }
    if let Some(key) = &s.ptt_key {
        if crate::ptt::keys::lookup(key).is_none() {
            return Err("That key can't be used for push-to-talk.".into());
        }
    }
    Ok(())
}

#[tauri::command]
pub fn get_voice_settings(core: tauri::State<'_, AppCore>) -> VoiceSettings {
    stored_settings(&core)
}

#[tauri::command]
pub fn set_voice_settings(
    app: tauri::AppHandle,
    core: tauri::State<'_, AppCore>,
    settings: VoiceSettings,
) -> Result<VoiceSettings, String> {
    check_settings(&settings)?;
    let json = serde_json::to_string(&settings).map_err(|e| e.to_string())?;
    core.running()?
        .store
        .set_setting(VOICE_SETTING, &json)
        .map_err(|e| e.to_string())?;
    // Switching push-to-talk on or off applies to a call that's on now, too.
    crate::apply_call_ptt(&app, &core);
    Ok(settings)
}

fn pcm_from_bytes(bytes: &[u8]) -> Result<Vec<i16>, String> {
    if !bytes.len().is_multiple_of(2) {
        return Err("The audio is cut off.".into());
    }
    Ok(bytes
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect())
}

fn bytes_from_pcm(pcm: &[i16]) -> Vec<u8> {
    pcm.iter().flat_map(|s| s.to_le_bytes()).collect()
}

/// The mic test: raw little-endian 16-bit PCM in, the same clip after Opus out.
#[tauri::command]
pub async fn voice_loopback(request: Request<'_>) -> Result<Response, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err("Send raw audio.".into());
    };
    let pcm = pcm_from_bytes(bytes)?;
    let out = tauri::async_runtime::spawn_blocking(move || yakluu_voice::loopback(&pcm))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    Ok(Response::new(bytes_from_pcm(&out)))
}

#[tauri::command]
pub fn os_name() -> &'static str {
    std::env::consts::OS
}

/// The system settings page for a permission. A fixed list: never an arbitrary URL.
pub fn privacy_url(os: &str, kind: &str) -> Option<&'static str> {
    match (os, kind) {
        ("macos", "microphone") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        }
        ("macos", "input_monitoring") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent")
        }
        ("macos", "camera") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")
        }
        ("macos", "screen") => {
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        }
        ("windows", "microphone") => Some("ms-settings:privacy-microphone"),
        ("windows", "camera") => Some("ms-settings:privacy-webcam"),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
}

/// Mac: whether YaKluu may record the screen, without asking. None elsewhere.
#[tauri::command]
pub fn screen_capture_allowed() -> Option<bool> {
    #[cfg(target_os = "macos")]
    // SAFETY: takes nothing, only reads the app's permission.
    return Some(unsafe { CGPreflightScreenCaptureAccess() });
    #[cfg(not(target_os = "macos"))]
    None
}

#[tauri::command]
pub fn open_privacy(kind: String) -> Result<(), String> {
    let os = std::env::consts::OS;
    let url = privacy_url(os, &kind).ok_or("Not available on this computer.")?;
    let opener = if os == "macos" { "open" } else { "explorer" };
    std::process::Command::new(opener)
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Couldn't open Settings: {e}"))
}

/// The webview may use the microphone without asking again (the system still
/// asks once); anything else gets the webview's usual answer.
pub fn permission(kind: PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Microphone | PermissionKind::Camera => PermissionResponse::Allow,
        _ => PermissionResponse::Default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_to_talk_keeps_the_call_mic_closed_until_the_key() {
        let mut s = VoiceSettings::default();
        assert_eq!(call_ptt_gate(&s), None);
        s.mode = InputMode::Ptt;
        // No key chosen yet: open mic, as in Settings.
        assert_eq!(call_ptt_gate(&s), None);
        s.ptt_key = Some("KeyV".into());
        assert_eq!(call_ptt_gate(&s), Some(false));
        s.mode = InputMode::Open;
        assert_eq!(call_ptt_gate(&s), None);
    }

    fn manifest_file(name: &str) -> String {
        std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(name))
            .unwrap()
    }

    #[test]
    fn settings_default_and_round_trip() {
        assert_eq!(parse_settings(None), VoiceSettings::default());
        assert_eq!(parse_settings(Some("not json")), VoiceSettings::default());
        let s = VoiceSettings {
            mode: InputMode::Ptt,
            ptt_key: Some("KeyV".into()),
            mic: Some("abc".into()),
            speaker: None,
            screen_quality: ScreenQuality::Hd720p30,
        };
        assert_eq!(parse_settings(Some(&serde_json::to_string(&s).unwrap())), s);
        assert_eq!(serde_json::to_value(InputMode::Ptt).unwrap(), "ptt");
        assert_eq!(VoiceSettings::default().mode, InputMode::Open);
    }

    #[test]
    fn settings_reject_long_device_ids() {
        let s = VoiceSettings {
            mic: Some("x".repeat(257)),
            ..Default::default()
        };
        assert!(check_settings(&s).is_err());
        let s = VoiceSettings {
            speaker: Some("x".repeat(257)),
            ..Default::default()
        };
        assert!(check_settings(&s).is_err());
        assert!(check_settings(&VoiceSettings::default()).is_ok());
    }

    #[test]
    fn screen_quality_defaults_to_1080p60_and_is_kept() {
        let old = parse_settings(Some(
            r#"{"mode":"open","ptt_key":null,"mic":null,"speaker":null}"#,
        ));
        assert_eq!(old.screen_quality, ScreenQuality::Hd1080p60);
        let s = VoiceSettings {
            screen_quality: ScreenQuality::Hd720p30,
            ..Default::default()
        };
        let json = serde_json::to_string(&s).unwrap();
        assert!(json.contains(r#""screen_quality":"720p30""#), "{json}");
        assert_eq!(parse_settings(Some(&json)), s);
    }

    #[test]
    fn settings_reject_unknown_ptt_keys() {
        let with = |k: &str| VoiceSettings {
            ptt_key: Some(k.into()),
            ..Default::default()
        };
        assert!(check_settings(&with("CapsLock")).is_err());
        assert!(check_settings(&with("MouseBack")).is_ok());
        assert!(check_settings(&with("KeyV")).is_ok());
    }

    #[test]
    fn loopback_bytes_round_trip() {
        let pcm = vec![0i16, 1, -1, i16::MAX, i16::MIN, 1234];
        assert_eq!(pcm_from_bytes(&bytes_from_pcm(&pcm)).unwrap(), pcm);
        assert_eq!(bytes_from_pcm(&[0x0102]), vec![0x02, 0x01]); // little-endian
        assert!(pcm_from_bytes(&[1, 2, 3]).is_err());
    }

    #[test]
    fn privacy_urls_are_a_fixed_list() {
        assert_eq!(
            privacy_url("macos", "input_monitoring"),
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent")
        );
        assert_eq!(
            privacy_url("macos", "microphone"),
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")
        );
        assert_eq!(
            privacy_url("windows", "microphone"),
            Some("ms-settings:privacy-microphone")
        );
        assert_eq!(privacy_url("windows", "input_monitoring"), None);
        assert_eq!(privacy_url("linux", "microphone"), None);
        assert_eq!(privacy_url("macos", "https://example.com"), None);
    }

    #[test]
    fn only_the_microphone_and_camera_are_allowed() {
        assert!(matches!(
            permission(PermissionKind::Microphone),
            PermissionResponse::Allow
        ));
        assert!(matches!(
            permission(PermissionKind::Camera),
            PermissionResponse::Allow
        ));
        assert!(matches!(
            permission(PermissionKind::Notifications),
            PermissionResponse::Default
        ));
    }

    #[test]
    fn camera_is_allowed_and_explained() {
        let plist = manifest_file("Info.plist");
        assert!(plist.contains("<key>NSCameraUsageDescription</key>"));
        assert!(plist.contains("<string>YaKluu uses the camera for video in calls.</string>"));
        let conf: serde_json::Value =
            serde_json::from_str(&manifest_file("tauri.conf.json")).unwrap();
        let path = conf["bundle"]["macOS"]["entitlements"].as_str().unwrap();
        let ent = manifest_file(path);
        assert!(ent.contains("<key>com.apple.security.device.camera</key>\n  <true/>"));
        assert_eq!(
            privacy_url("macos", "camera"),
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_Camera")
        );
        assert_eq!(
            privacy_url("macos", "screen"),
            Some("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")
        );
        assert_eq!(
            privacy_url("windows", "camera"),
            Some("ms-settings:privacy-webcam")
        );
    }

    #[test]
    fn mac_explains_the_microphone() {
        let plist = manifest_file("Info.plist");
        assert!(plist.contains("<key>NSMicrophoneUsageDescription</key>"));
        assert!(plist.contains(
            "<string>YaKluu uses the microphone for voice calls and the mic test.</string>"
        ));
    }

    #[test]
    fn mac_signature_allows_the_microphone() {
        // Signed with the hardened runtime, a Mac app may only use the
        // microphone if its entitlements say so; otherwise macOS refuses
        // without asking.
        let conf: serde_json::Value =
            serde_json::from_str(&manifest_file("tauri.conf.json")).unwrap();
        let path = conf["bundle"]["macOS"]["entitlements"]
            .as_str()
            .expect("bundle.macOS.entitlements");
        let plist = manifest_file(path);
        assert!(plist.contains("<key>com.apple.security.device.audio-input</key>\n  <true/>"));
    }

    #[test]
    fn main_window_keeps_running_when_covered() {
        // Sharing another window covers YaKluu's; a throttled webview would
        // stop taking frames.
        let conf: serde_json::Value =
            serde_json::from_str(&manifest_file("tauri.conf.json")).unwrap();
        assert_eq!(
            conf["app"]["windows"][0]["backgroundThrottling"],
            "disabled"
        );
    }

    #[test]
    fn main_window_is_built_in_code() {
        let conf: serde_json::Value =
            serde_json::from_str(&manifest_file("tauri.conf.json")).unwrap();
        let w = &conf["app"]["windows"][0];
        assert_eq!(w["label"], "main");
        assert_eq!(w["create"], false);
    }
}
