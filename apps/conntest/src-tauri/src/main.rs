// Prevents an extra console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;

use std::time::Duration;

use tauri::{Emitter, Manager};
use yakluu_net::{load_or_create, KeychainStore, NetMode, Node, PathKind};

use commands::new_shared;

fn main() {
    tauri::Builder::default()
        .setup(|app| {
            let identity = load_or_create(&KeychainStore::new("app.yakluu.conntest", "identity"));
            let node =
                tauri::async_runtime::block_on(Node::start(identity.secret, NetMode::Internet))
                    .map_err(|e| e.to_string())?;
            let shared = new_shared(node, identity.warning);
            app.manage(shared.clone());

            // Tell the UI whenever the connection switches between direct and relay.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut last = PathKind::Unknown;
                loop {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    let now = {
                        let st = shared.lock().await;
                        match st.peer {
                            Some(peer) => st.node.path(peer),
                            None => PathKind::Unknown,
                        }
                    };
                    if now != last {
                        last = now;
                        let _ = handle.emit("path-changed", now);
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_my_code,
            commands::pair,
            commands::run_test
        ])
        .run(tauri::generate_context!())
        .expect("error while running YaKluu Connection Test");
}
