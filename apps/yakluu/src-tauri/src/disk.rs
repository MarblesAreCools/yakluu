//! What the app says about full disks: this one, or a contact's.

use serde::Serialize;
use tauri::State;

use crate::core::{AppCore, Running};

#[derive(Serialize, Clone, Debug, PartialEq, Default)]
pub struct DiskView {
    /// Attachments and vault files there's no room for here.
    pub waiting: Vec<String>,
    pub bytes: u64,
    /// Contacts whose disk is too full for something of mine.
    pub full: Vec<String>,
}

pub const DISK_NOTICE: &str = "Your disk is almost full. Files are waiting until there's space.";

pub fn disk_view(r: &Running) -> DiskView {
    let held = r.store.held();
    let contacts = r.store.contacts().unwrap_or_default();
    let full = contacts.iter().filter(|c| r.store.their_disk_full(&c.key));
    DiskView {
        bytes: held.as_ref().map_or(0, |h| h.bytes),
        full: full.map(|c| hex::encode(c.key)).collect(),
        waiting: held.map_or(vec![], |h| h.ids.iter().map(hex::encode).collect()),
    }
}

#[tauri::command]
pub fn disk_status(core: State<'_, AppCore>) -> Result<DiskView, String> {
    Ok(disk_view(core.running()?))
}

/// Looks again whether there's room.
#[tauri::command]
pub fn disk_retry(core: State<'_, AppCore>) -> Result<(), String> {
    core.running()?.messenger.retry_held();
    Ok(())
}
