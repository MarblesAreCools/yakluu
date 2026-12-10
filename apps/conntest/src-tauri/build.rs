fn main() {
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&["get_my_code", "pair", "run_test"]),
    ))
    .expect("failed to run tauri build script");
}
