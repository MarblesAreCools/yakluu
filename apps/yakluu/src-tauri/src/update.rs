//! Updates, only when asked: Settings' "Check for updates" finds a newer signed
//! release on GitHub, and "Update and restart" installs it.

use std::sync::Mutex;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The update found by the last check, until it's installed.
#[derive(Default)]
pub struct UpdateState(Mutex<Option<Update>>);

#[derive(Clone, Serialize)]
struct Progress {
    done: u64,
    total: Option<u64>,
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// The newer version on GitHub, if there is one.
#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    state: State<'_, UpdateState>,
) -> Result<Option<String>, String> {
    let found = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| {
            eprintln!("update check failed: {e}");
            e.to_string()
        })?;
    let version = found.as_ref().map(|u| u.version.clone());
    *state.0.lock().unwrap_or_else(|e| e.into_inner()) = found;
    Ok(version)
}

/// Downloads and installs the update found by the last check, then restarts.
/// Taken out first, so a second press doesn't download it twice; put back if
/// it fails, so it can be tried again.
#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, UpdateState>) -> Result<(), String> {
    let update = state
        .0
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or("Check for updates first.")?;
    let mut done = 0u64;
    let result = update
        .download_and_install(
            |n, total| {
                done += n as u64;
                let _ = app.emit("update-progress", Progress { done, total });
            },
            || {},
        )
        .await;
    if let Err(e) = result {
        eprintln!("update install failed: {e}");
        *state.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(update);
        return Err(e.to_string());
    }
    app.restart()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    const ENDPOINT: &str =
        "https://github.com/MarblesAreCools/yakluu/releases/latest/download/latest.json";

    fn conf() -> Value {
        serde_json::from_str(include_str!("../tauri.conf.json")).unwrap()
    }

    #[test]
    fn updater_config_is_safe() {
        let c = conf();
        let u = &c["plugins"]["updater"];
        let key = u["pubkey"].as_str().expect("a public key");
        assert!(!key.is_empty());
        // The public half only: the private one never goes in the repo.
        let decoded = String::from_utf8(base64_decode(key)).unwrap();
        assert!(decoded.contains("public key"), "{decoded}");
        assert!(!decoded.to_lowercase().contains("secret key"));
        assert_eq!(u["endpoints"], serde_json::json!([ENDPOINT]));
        assert_eq!(u["requireSignedVersion"], true);
        for (k, _) in u.as_object().unwrap() {
            assert!(!k.starts_with("dangerous"), "{k}");
        }
        assert_eq!(c["bundle"]["createUpdaterArtifacts"], true);
    }

    #[test]
    fn versions_agree() {
        let tauri = conf()["version"].as_str().unwrap().to_string();
        let cargo: toml::Value = toml::from_str(include_str!("../Cargo.toml")).unwrap();
        let pkg: Value = serde_json::from_str(include_str!("../../package.json")).unwrap();
        assert_eq!(cargo["package"]["version"].as_str(), Some(tauri.as_str()));
        assert_eq!(pkg["version"].as_str(), Some(tauri.as_str()));
    }

    fn base64_decode(s: &str) -> Vec<u8> {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(s).unwrap()
    }
}
