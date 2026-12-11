const COMMANDS: &[&str] = &[
    "app_version",
    "check_update",
    "install_update",
    "update_installing",
    "get_state",
    "add_contact",
    "messages",
    "pinned",
    "send",
    "edit",
    "delete",
    "react",
    "pin",
    "set_profile",
    "dismiss_first_run",
    "set_viewing",
    "mark_read",
    "attach_paths",
    "upload_begin",
    "upload_chunk",
    "upload_finish",
    "set_poster",
    "discard_staged",
    "save_attachment",
    "retry_attachment",
    "pair_start",
    "pair_cancel",
    "devices",
    "remove_device",
    "get_keep_awake",
    "set_keep_awake",
    "set_badge",
    "get_autostart",
    "set_autostart",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri build script");
}
