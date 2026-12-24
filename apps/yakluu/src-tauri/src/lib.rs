//! The YaKluu desktop app.

mod awake;
mod badge;
pub mod calls;
pub mod commands;
pub mod core;
#[cfg(debug_assertions)]
mod dev;
pub mod disk;
mod emojis;
mod extras;
pub mod games;
mod gifs;
pub mod groups;
mod links;
pub mod live;
pub mod media;
mod net;
mod notify;
pub mod ptt;
mod push;
pub mod remote;
mod tray;
mod unread;
pub mod update;
pub mod vault;
pub mod voice;

use std::path::PathBuf;

use tauri::{AppHandle, Emitter, Manager, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use yakluu_net::{KeyStore, KeychainStore, NetMode};

use crate::core::{AppCore, KEYCHAIN_SERVICE};

/// The app's core, reached through the app handle, for tasks that outlive `setup`.
#[derive(Clone)]
struct CoreRef(AppHandle);

impl std::ops::Deref for CoreRef {
    type Target = AppCore;
    fn deref(&self) -> &AppCore {
        self.0.state::<AppCore>().inner()
    }
}

const AUTOSTART_MARKER: &str = "autostart-set";

/// Where data and keys live. Debug builds can point both at a folder with
/// `YAKLUU_DEV_DIR`, so two copies can run side by side for testing.
struct Locations {
    data_dir: PathBuf,
    db_keys: Box<dyn KeyStore>,
    id_keys: Box<dyn KeyStore>,
    dev: bool,
}

fn locations(app: &tauri::App) -> tauri::Result<Locations> {
    #[cfg(debug_assertions)]
    if let Some(dir) = dev::dir() {
        return Ok(Locations {
            db_keys: dev::keys(&dir, "db-key"),
            id_keys: dev::keys(&dir, "identity"),
            data_dir: dir,
            dev: true,
        });
    }
    Ok(Locations {
        data_dir: app.path().app_data_dir()?,
        db_keys: Box::new(KeychainStore::new(KEYCHAIN_SERVICE, "db-key")),
        id_keys: Box::new(KeychainStore::new(KEYCHAIN_SERVICE, "identity")),
        dev: false,
    })
}

fn dev_mode() -> bool {
    #[cfg(debug_assertions)]
    return dev::dir().is_some();
    #[cfg(not(debug_assertions))]
    false
}

#[tauri::command]
fn get_autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> Result<bool, String> {
    let launcher = app.autolaunch();
    let result = if on {
        launcher.enable()
    } else {
        launcher.disable()
    };
    result.map_err(|_| {
        "Couldn't change the login setting. Try again from your system settings.".to_string()
    })?;
    Ok(launcher.is_enabled().unwrap_or(on))
}

/// Passed when the system starts YaKluu at login.
const AUTOSTART_ARG: &str = "--autostart";

/// Launch at login is on by default; it's set once, so the user can turn it
/// off. While it's on, it's re-saved each start so it follows the app if the
/// app moves (the saved path is the app's location at the time).
fn setup_autostart(app: &tauri::App, data_dir: &std::path::Path, dev: bool) {
    if dev {
        return;
    }
    let exe = std::env::current_exe().unwrap_or_default();
    if !autostart_location_ok(&exe) {
        return; // Running from the disk image or a temporary copy; wait for the real install.
    }
    let launcher = app.autolaunch();
    let marker = data_dir.join(AUTOSTART_MARKER);
    if !marker.exists() {
        if launcher.enable().is_ok() {
            let _ = std::fs::write(marker, b"1");
        }
    } else if launcher.is_enabled().unwrap_or(false) {
        let _ = launcher.enable();
    }
}

/// macOS runs apps opened from a disk image or from Downloads from a temporary
/// location that's gone after a restart; launching from there at login fails.
fn autostart_location_ok(exe: &std::path::Path) -> bool {
    let p = exe.to_string_lossy();
    !(p.contains("/AppTranslocation/") || p.starts_with("/Volumes/"))
}

/// Tells phones with notifications on about an unread arrival, in the background.
fn push_arrival(
    core: &AppCore,
    running: &crate::core::Running,
    contact: &yakluu_core::Key,
    ev: &yakluu_core::messenger::UiEvent,
) {
    let Some(pusher) = running.pusher.clone() else {
        return;
    };
    let store = running.store.clone();
    let name = groups::arrival_name(&store, ev);
    let total = core.unread_total();
    let contact = *contact;
    tauri::async_runtime::spawn(async move {
        pusher
            .notify(&store, &contact, &name, total, std::time::Instant::now())
            .await;
    });
}

/// Tells paired phones about a call, in the background.
fn push_call(core: &AppCore, contact: yakluu_core::Key, body: String) {
    let Ok(running) = core.running() else { return };
    let Some(pusher) = running.pusher.clone() else {
        return;
    };
    let store = running.store.clone();
    let total = core.unread_total();
    tauri::async_runtime::spawn(async move {
        pusher.notify_call(&store, &contact, &body, total).await;
    });
}

/// Turns call events into screens, lines, notifications and push-to-talk.
async fn call_loop(
    handle: AppHandle,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<yakluu_call::CallEvent>,
) {
    use calls::Effect;
    let mut last = yakluu_call::Phase::Idle;
    while let Some(ev) = rx.recv().await {
        let core = handle.state::<AppCore>();
        for fx in calls::handle(&core, &ev, &mut last) {
            match fx {
                Effect::Ring { peer } => {
                    tray::show_main(&handle);
                    let body = notify::incoming_call_body(&calls::name_of(&core, &peer));
                    notify::show_ring(&handle, &body);
                    push_call(&core, peer, body);
                }
                Effect::Missed { peer } => {
                    let body = notify::missed_call_body(&calls::name_of(&core, &peer));
                    let focused = handle.get_webview_window("main").is_some_and(|w| {
                        w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false)
                    });
                    if !(focused && core.viewing() == Some(peer)) {
                        notify::show(&handle, &body);
                    }
                    push_call(&core, peer, body);
                }
                Effect::Started | Effect::Stopped => apply_call_ptt(&handle, &core),
            }
        }
    }
}

/// In push-to-talk mode, a call sends only while the key is held. The gate
/// stays closed between calls, and the key is watched only during one.
pub fn apply_call_ptt(handle: &AppHandle, core: &AppCore) {
    let Ok(r) = core.running() else { return };
    let settings = voice::stored_settings(core);
    let gate = voice::call_ptt_gate(&settings);
    r.calls.set_ptt(gate);
    let in_call = !matches!(r.calls.view().phase, yakluu_call::Phase::Idle);
    let key = settings.ptt_key.filter(|_| gate.is_some() && in_call);
    let Some(key) = key else {
        let _ = ptt::call_ptt(handle, None, Box::new(|_| {}));
        return;
    };
    let calls = r.calls.clone();
    let status = ptt::call_ptt(
        handle,
        Some(&key),
        Box::new(move |down| calls.set_ptt(Some(down))),
    );
    if !matches!(status, Ok(ptt::PttStatus::Listening)) {
        let _ = handle.emit("call-ptt-problem", ());
    }
}

/// Answers the `yakluu-media` scheme: attachments for the window, nothing else.
fn media_response(app: &AppHandle, request: &http::Request<Vec<u8>>) -> http::Response<Vec<u8>> {
    let core = app.state::<AppCore>();
    let (status, headers, body) = match core.running() {
        Ok(r) => {
            let range = request
                .headers()
                .get(http::header::RANGE)
                .and_then(|v| v.to_str().ok());
            let thumb = request.uri().query() == Some("thumb");
            let path = request.uri().path();
            if path.starts_with("/staged/") {
                media::respond_staged(&r.staging, path, range)
            } else if path.starts_with("/saved/") {
                gifs::respond_saved(&r.gif_files, &r.store, path, range)
            } else {
                media::respond(&r.media, &r.store, path, thumb, range)
            }
        }
        Err(_) => (503, Vec::new(), Vec::new()),
    };
    let mut res = http::Response::builder().status(status);
    for (k, v) in headers {
        res = res.header(k, v);
    }
    let origin = request
        .headers()
        .get(http::header::ORIGIN)
        .and_then(|v| v.to_str().ok());
    if let Some(o) = media::cors_origin(origin) {
        res = res
            .header(http::header::ACCESS_CONTROL_ALLOW_ORIGIN, o)
            .header(http::header::VARY, "Origin");
    }
    res.body(body).unwrap_or_default()
}

pub fn run() {
    let mut builder = tauri::Builder::default();
    if !dev_mode() {
        // Opening YaKluu again just brings the running copy to the front, so two
        // copies never share one database.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, _, _| {
            tray::show_main(app)
        }));
    }
    let app = builder
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART_ARG]),
        ))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(update::UpdateState::default())
        .manage(ptt::Ptt::default())
        .register_asynchronous_uri_scheme_protocol("yakluu-media", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(media_response(&app, &request));
            });
        })
        .setup(|app| {
            // Built here, not from the config, so the microphone permission is ours to answer.
            let config = app
                .config()
                .app
                .windows
                .first()
                .cloned()
                .ok_or("no window in tauri.conf.json")?;
            tauri::WebviewWindowBuilder::from_config(app.handle(), &config)?
                .on_permission_request(|_, kind| voice::permission(kind))
                .build()?;
            let Locations {
                data_dir,
                db_keys,
                id_keys,
                dev,
            } = locations(app)?;
            let (core, rx) = tauri::async_runtime::block_on(AppCore::start(
                &data_dir,
                db_keys.as_ref(),
                id_keys.as_ref(),
                NetMode::Internet,
            ));
            app.manage(core);
            app.manage(awake::Awake::default());
            app.state::<awake::Awake>().refresh(&app.state::<AppCore>());

            setup_autostart(app, &data_dir, dev);
            tray::install(app)?;
            // Started at login: stay in the tray. Otherwise the user opened us
            // (or pressed "Update and restart", which restarts with the same arguments).
            app.state::<update::UpdateState>().set_dir(&data_dir);
            let autostart = std::env::args().any(|a| a == AUTOSTART_ARG);
            if update::starts_visible(autostart, &data_dir) {
                tray::show_main(app.handle());
            }

            if let Some(call_rx) = app
                .state::<AppCore>()
                .running()
                .ok()
                .and_then(|r| r.take_call_events())
            {
                // Push-to-talk users never start a call with the mic open.
                apply_call_ptt(app.handle(), &app.state::<AppCore>());
                tauri::async_runtime::spawn(call_loop(app.handle().clone(), call_rx));
            }

            if let Some(mut rx) = rx {
                let handle = app.handle().clone();
                live::watch(handle.clone());
                tauri::async_runtime::spawn(remote::serve(CoreRef(handle.clone())));
                // Every UI event goes to this window (and, through the core, to paired phones).
                let mut events = handle.state::<AppCore>().subscribe();
                let window = handle.clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        match events.recv().await {
                            Ok(view) => {
                                if view == crate::core::UiEventView::Devices {
                                    window
                                        .state::<awake::Awake>()
                                        .refresh(&window.state::<AppCore>());
                                }
                                let _ = window.emit("ui-event", view);
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                            Err(_) => break,
                        }
                    }
                });
                tauri::async_runtime::spawn(async move {
                    let mut notifier = notify::Notifier::default();
                    while let Some(ev) = rx.recv().await {
                        let core = handle.state::<AppCore>();
                        let Ok(running) = core.running() else {
                            continue;
                        };
                        notifier.on_event(&handle, running, core.viewing(), &ev);
                        if let Some(view) = running.event_view(&ev) {
                            core.publish(view);
                        }
                        if let Some(contact) = crate::core::arrival(&ev) {
                            if core.on_arrived(&contact) {
                                push_arrival(&core, running, &contact, &ev);
                            }
                        }
                    }
                });
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // During a call the page must keep running: minimize, don't hide.
                let in_call = window
                    .state::<AppCore>()
                    .running()
                    .is_ok_and(|r| calls::close_minimizes(r.calls.view().phase));
                let _ = if in_call {
                    window.minimize()
                } else {
                    window.hide()
                };
                api.prevent_close();
            }
        })
        .invoke_handler(tauri::generate_handler![
            update::app_version,
            update::check_update,
            update::install_update,
            update::update_installing,
            commands::get_state,
            commands::add_contact,
            groups::group_create,
            groups::group_rename,
            groups::group_add,
            groups::group_remove,
            groups::group_leave,
            groups::group_hide,
            commands::messages,
            commands::pinned,
            commands::files,
            commands::send,
            vault::vault_list,
            vault::vault_lines,
            vault::vault_seen,
            vault::vault_add,
            vault::vault_remove,
            vault::vault_download,
            disk::disk_status,
            games::game_start,
            games::game_move,
            games::game_moves,
            games::game_list,
            games::game_play,
            disk::disk_retry,
            vault::vault_save,
            live::live_list,
            live::live_share,
            live::live_edit,
            live::live_keep,
            live::live_stop,
            live::live_release,
            live::live_open,
            emojis::my_emojis,
            emojis::custom_emojis,
            emojis::emoji_image,
            emojis::emoji_add,
            emojis::emoji_rename,
            emojis::emoji_remove,
            commands::preview_image,
            gifs::gif_search,
            gifs::gif_pick,
            gifs::gif_favorite_hit,
            gifs::gif_favorite_att,
            gifs::gif_upload,
            gifs::gif_saved,
            gifs::gif_remove,
            gifs::gif_send_saved,
            commands::link_preview,
            commands::extras_settings,
            commands::set_extras_setting,
            commands::edit,
            commands::delete,
            commands::react,
            commands::pin,
            commands::set_profile,
            commands::dismiss_first_run,
            commands::set_viewing,
            commands::mark_read,
            commands::attach_paths,
            commands::upload_begin,
            commands::upload_chunk,
            commands::upload_finish,
            commands::set_poster,
            commands::discard_staged,
            commands::save_attachment,
            commands::retry_attachment,
            remote::pair_start,
            remote::pair_cancel,
            remote::devices,
            remote::remove_device,
            awake::get_keep_awake,
            awake::set_keep_awake,
            badge::set_badge,
            get_autostart,
            set_autostart,
            voice::get_voice_settings,
            voice::set_voice_settings,
            voice::voice_loopback,
            voice::os_name,
            voice::open_privacy,
            ptt::ptt_start,
            ptt::ptt_stop,
            calls::call_start,
            calls::call_accept,
            calls::call_decline,
            calls::call_leave,
            calls::call_mute,
            calls::call_deafen,
            calls::call_state,
            calls::call_audio,
            calls::call_listen,
            calls::video_set,
            voice::screen_capture_allowed,
            calls::video_send,
            calls::video_listen,
            calls::call_lines
        ])
        .build(tauri::generate_context!())
        .expect("error while building YaKluu");

    app.run(|handle, event| match event {
        // Quitting from the tray: tell the partner we're going offline.
        tauri::RunEvent::Exit => {
            if let Some(core) = handle.try_state::<AppCore>() {
                tauri::async_runtime::block_on(core.shutdown());
            }
        }
        // macOS: clicking the Dock icon brings the hidden window back.
        #[cfg(target_os = "macos")]
        tauri::RunEvent::Reopen { .. } => tray::show_main(handle),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    use super::autostart_location_ok;
    use std::path::Path;

    #[test]
    fn autostart_skips_temporary_mac_locations() {
        assert!(autostart_location_ok(Path::new(
            "/Applications/YaKluu.app/Contents/MacOS/yakluu"
        )));
        assert!(autostart_location_ok(Path::new(
            r"C:\Users\Ana\AppData\Local\YaKluu\yakluu.exe"
        )));
        assert!(!autostart_location_ok(Path::new(
            "/Volumes/YaKluu/YaKluu.app/Contents/MacOS/yakluu"
        )));
        assert!(!autostart_location_ok(Path::new(
            "/private/var/folders/x/AppTranslocation/ABC/d/YaKluu.app/Contents/MacOS/yakluu"
        )));
    }
}
