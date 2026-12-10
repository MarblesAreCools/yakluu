//! Keeps the computer from sleeping while phones are paired, so they can reach it.
//! The screen may still turn off. Settings → Phones can turn this off.

use std::sync::Mutex;

use crate::core::AppCore;

pub const KEEP_AWAKE_SETTING: &str = "keep_awake";

/// On by default once a phone is paired; never without one.
pub fn wanted(paired_phones: usize, setting: Option<&str>) -> bool {
    paired_phones > 0 && setting != Some("0")
}

pub fn setting_on(core: &AppCore) -> bool {
    let setting = core
        .running()
        .ok()
        .and_then(|r| r.store.setting(KEEP_AWAKE_SETTING).ok().flatten());
    setting.as_deref() != Some("0")
}

#[derive(Default)]
pub struct Awake(Mutex<Option<keepawake::KeepAwake>>);

impl Awake {
    /// Holds or lets go of the system's sleep block to match phones and setting.
    pub fn refresh(&self, core: &AppCore) {
        let Ok(r) = core.running() else { return };
        let phones = r.store.devices().map(|d| d.len()).unwrap_or(0);
        let setting = r.store.setting(KEEP_AWAKE_SETTING).ok().flatten();
        let want = wanted(phones, setting.as_deref());
        let mut held = self.0.lock().expect("awake lock");
        if want && held.is_none() {
            *held = keepawake::Builder::default()
                .idle(true)
                .reason("Your phone reaches your messages through this computer")
                .app_name("YaKluu")
                .app_reverse_domain("app.yakluu.desktop")
                .create()
                .ok();
        } else if !want {
            *held = None;
        }
    }
}

#[tauri::command]
pub fn get_keep_awake(core: tauri::State<'_, AppCore>) -> bool {
    setting_on(&core)
}

#[tauri::command]
pub fn set_keep_awake(
    core: tauri::State<'_, AppCore>,
    awake: tauri::State<'_, Awake>,
    on: bool,
) -> Result<bool, String> {
    let r = core.running()?;
    r.store
        .set_setting(KEEP_AWAKE_SETTING, if on { "1" } else { "0" })
        .map_err(|e| e.to_string())?;
    awake.refresh(&core);
    Ok(on)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_awake_only_with_phones_and_setting_on() {
        assert!(!wanted(0, None));
        assert!(!wanted(0, Some("1")));
        assert!(wanted(1, None));
        assert!(wanted(2, Some("1")));
        assert!(!wanted(1, Some("0")));
    }
}
