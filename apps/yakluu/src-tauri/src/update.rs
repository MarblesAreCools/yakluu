//! Updates, only when asked: Settings' "Check for updates" finds a newer signed
//! release on GitHub, and "Update and restart" installs it.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_updater::{Update, UpdaterBuilder, UpdaterExt};

/// Longest a check may take before it counts as failed (a stalled connection).
const CHECK_TIMEOUT: Duration = Duration::from_secs(30);
/// Longest the download may take: generous for a slow connection, not forever.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(15 * 60);
/// Left in the data folder before an update restarts the app, so the window
/// opens after it even when the app was started at login (it restarts with
/// the same arguments, `--autostart` included).
const SHOW_AFTER_UPDATE: &str = "show-after-update";

/// The update found by the last check, and whether it's being installed.
/// Lives as long as the app, so closing Settings mid-install changes nothing.
pub struct Pending<T> {
    found: Mutex<Option<T>>,
    installing: Mutex<bool>,
    /// The app's data folder (where the show-after-update note goes).
    dir: Mutex<Option<std::path::PathBuf>>,
}

impl<T> Default for Pending<T> {
    fn default() -> Self {
        Pending {
            found: Mutex::new(None),
            installing: Mutex::new(false),
            dir: Mutex::new(None),
        }
    }
}

const BUSY: &str = "An update is already being installed.";
/// A release exists but its files (latest.json) aren't up yet: CI is still building.
pub const PREPARING: &str = "An update is being prepared. Try again in a few minutes.";

impl<T> Pending<T> {
    /// Keeps what a check found; refused while an update is being installed.
    pub fn store(&self, found: Option<T>) -> Result<(), String> {
        let installing = self.installing.lock().unwrap_or_else(|e| e.into_inner());
        if *installing {
            return Err(BUSY.into());
        }
        *self.found.lock().unwrap_or_else(|e| e.into_inner()) = found;
        Ok(())
    }

    /// Takes the found update to install it; only one install at a time.
    pub fn begin(&self) -> Result<T, String> {
        let mut installing = self.installing.lock().unwrap_or_else(|e| e.into_inner());
        if *installing {
            return Err(BUSY.into());
        }
        let found = self
            .found
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
            .ok_or("Check for updates first.")?;
        *installing = true;
        Ok(found)
    }

    /// The install failed: keep the update so it can be tried again.
    pub fn failed(&self, update: T) {
        *self.found.lock().unwrap_or_else(|e| e.into_inner()) = Some(update);
        *self.installing.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }

    pub fn set_dir(&self, dir: &Path) {
        *self.dir.lock().unwrap_or_else(|e| e.into_inner()) = Some(dir.to_path_buf());
    }

    fn dir(&self) -> Option<std::path::PathBuf> {
        self.dir.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn installing(&self) -> bool {
        *self.installing.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub type UpdateState = Pending<Update>;

/// Whether to open the window at start: always, unless started at login, and
/// once after an update whatever the arguments.
pub fn starts_visible(autostart: bool, data_dir: &Path) -> bool {
    let after_update = std::fs::remove_file(data_dir.join(SHOW_AFTER_UPDATE)).is_ok();
    !autostart || after_update
}

fn show_after_restart(data_dir: &Path) {
    let _ = std::fs::create_dir_all(data_dir);
    let _ = std::fs::write(data_dir.join(SHOW_AFTER_UPDATE), b"");
}

#[derive(Clone, Serialize)]
struct Progress {
    done: u64,
    total: Option<u64>,
}

/// Asks the update address, giving up after `timeout`.
pub async fn find(builder: UpdaterBuilder, timeout: Duration) -> Result<Option<Update>, String> {
    builder
        .timeout(timeout)
        .build()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| match e {
            tauri_plugin_updater::Error::ReleaseNotFound => PREPARING.to_string(),
            e => e.to_string(),
        })
}

#[tauri::command]
pub fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

/// Whether an update is being installed (Settings reopened mid-install).
#[tauri::command]
pub fn update_installing(state: State<'_, UpdateState>) -> bool {
    state.installing()
}

/// The newer version on GitHub, if there is one.
#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    state: State<'_, UpdateState>,
) -> Result<Option<String>, String> {
    if state.installing() {
        return Err(BUSY.into());
    }
    let found = find(app.updater_builder(), CHECK_TIMEOUT)
        .await
        .inspect_err(|e| eprintln!("update check failed: {e}"))?;
    let version = found.as_ref().map(|u| u.version.clone());
    state.store(found)?;
    Ok(version)
}

/// Downloads and installs the update found by the last check, then restarts
/// (on Windows the installer does that). Only one at a time; if it fails, the
/// update is kept so it can be tried again.
#[tauri::command]
pub async fn install_update(app: AppHandle, state: State<'_, UpdateState>) -> Result<(), String> {
    let mut update = state.begin()?;
    update.timeout = Some(DOWNLOAD_TIMEOUT);
    let data_dir = state.dir();
    if let Some(dir) = &data_dir {
        show_after_restart(dir);
    }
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
        if let Some(dir) = &data_dir {
            let _ = std::fs::remove_file(dir.join(SHOW_AFTER_UPDATE));
        }
        state.failed(update);
        return Err(e.to_string());
    }
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::time::{Duration, Instant};

    #[test]
    fn one_install_at_a_time() {
        let p = Pending::<u32>::default();
        assert!(p.begin().is_err(), "nothing found yet");
        p.store(Some(7)).unwrap();
        assert_eq!(p.begin(), Ok(7));
        // While installing: no second install, and no new check replacing it.
        p.store(Some(8)).unwrap_err();
        assert!(p.begin().is_err());
        // It failed: it can be tried again.
        p.failed(7);
        assert_eq!(p.begin(), Ok(7));
    }

    #[test]
    fn window_shows_after_an_update_even_when_started_at_login() {
        let dir = tempfile::tempdir().unwrap();
        assert!(starts_visible(false, dir.path()));
        assert!(!starts_visible(true, dir.path()));
        show_after_restart(dir.path());
        assert!(starts_visible(true, dir.path()));
        // Only once: the next login start stays in the tray.
        assert!(!starts_visible(true, dir.path()));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn check_gives_up_on_a_stalled_server() {
        // Accepts the connection and never answers.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}/latest.json", listener.local_addr().unwrap());
        let mut ctx = tauri::test::mock_context(tauri::test::noop_assets());
        ctx.config_mut()
            .plugins
            .0
            .insert("updater".into(), conf()["plugins"]["updater"].clone());
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(ctx)
            .unwrap();
        let builder = app
            .updater_builder()
            .endpoints(vec![url.parse().unwrap()])
            .unwrap();
        let started = Instant::now();
        let found = tokio::time::timeout(
            Duration::from_secs(10),
            find(builder, Duration::from_millis(500)),
        )
        .await
        .expect("the check gives up by itself");
        assert!(found.is_err());
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(listener);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn check_says_preparing_when_latest_json_is_missing() {
        // A release whose files are still being built: latest.json is a 404.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/latest.json", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for mut s in listener.incoming().flatten() {
                let mut buf = [0u8; 4096];
                let _ = s.read(&mut buf);
                let _ = s.write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                );
            }
        });
        let mut updater = conf()["plugins"]["updater"].clone();
        updater["dangerousInsecureTransportProtocol"] = Value::Bool(true);
        let mut ctx = tauri::test::mock_context(tauri::test::noop_assets());
        ctx.config_mut().plugins.0.insert("updater".into(), updater);
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(ctx)
            .unwrap();
        let builder = app
            .updater_builder()
            .endpoints(vec![url.parse().unwrap()])
            .unwrap();
        let found = find(builder, Duration::from_secs(5)).await;
        assert_eq!(found.err().as_deref(), Some(PREPARING));
    }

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
