const COMMANDS: &[&str] = &[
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
