//! Tauri commands. The logic lives in `*_impl` functions that take `&AppCore`,
//! so it can be tested without a window.

use base64::{engine::general_purpose::STANDARD as B64, Engine};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};
use yakluu_core::apply::{
    local_delete, local_edit, local_pin, local_react, local_send_trimmed,
    set_my_profile_and_broadcast, MAX_NAME,
};
use yakluu_core::avatar::{validate_avatar, AvatarError};
use yakluu_core::{new_id, now_ms, Contact, Event, EventBody, MsgId, Profile};
use yakluu_net::{safety_number, ContactCode};

use crate::core::{AppCore, ContactView, MeView, MessageView};
use crate::extras::{self, ExtrasSettings};
use crate::groups::GroupView;
use crate::links::PreviewView;
use crate::media::{att_from_hex, attachment_view, FilePage, FileView, Staged};
use crate::unread::ViewerId;

#[derive(Serialize, Clone, Debug)]
pub struct InitialState {
    pub me: Option<MeView>,
    pub contacts: Vec<ContactView>,
    pub groups: Vec<GroupView>,
    pub first_run: bool,
    pub warning: Option<String>,
    pub startup_error: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
pub struct Added {
    pub safety_number: String,
    pub contact: ContactView,
}

pub const PAGE: usize = 50;

pub fn key_from_hex(s: &str) -> Result<[u8; 32], String> {
    hex::decode(s)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| "Unknown contact.".to_string())
}

pub fn id_from_hex(s: &str) -> Result<MsgId, String> {
    hex::decode(s)
        .ok()
        .and_then(|b| b.try_into().ok())
        .ok_or_else(|| "That message no longer exists.".to_string())
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

pub fn get_state_impl(core: &AppCore) -> InitialState {
    let (me, contacts, groups) = match core.running() {
        Ok(r) => (
            r.me().ok(),
            r.store
                .contacts()
                .unwrap_or_default()
                .iter()
                .map(|c| r.contact_view(c))
                .collect(),
            r.group_views(),
        ),
        Err(_) => (None, vec![], vec![]),
    };
    InitialState {
        me,
        contacts,
        groups,
        first_run: core.first_run(),
        warning: core.warning.clone(),
        startup_error: core.startup_error.clone(),
    }
}

pub fn add_contact_impl(
    core: &AppCore,
    code: &str,
    nickname: Option<String>,
) -> Result<Added, String> {
    let r = core.running()?;
    let parsed = ContactCode::parse(code).map_err(err)?;
    let key = parsed.key;
    if key == r.node.public_key() {
        return Err("That's your own code. Paste your partner's code.".into());
    }
    if r.store.contact(&key).map_err(err)?.is_some() {
        return Err("You've already added this contact.".into());
    }
    let nickname = nickname
        .map(|n| n.trim().chars().take(MAX_NAME).collect::<String>())
        .filter(|n| !n.is_empty());
    let contact = Contact {
        key,
        nickname,
        name: None,
        avatar: None,
        added_at: now_ms(),
    };
    r.store.add_contact(&contact).map_err(err)?;
    // Introduce ourselves: they learn our name and picture once connected.
    let me = r.store.my_profile().map_err(err)?;
    if !me.name.trim().is_empty() {
        let now = now_ms();
        r.store
            .enqueue(
                &key,
                &Event {
                    id: new_id(now),
                    ts: now,
                    body: EventBody::Profile {
                        name: me.name.clone(),
                        avatar: me.avatar.clone(),
                    },
                },
            )
            .map_err(err)?;
    }
    r.messenger.add_contact_runtime(key);
    r.messenger.notify_outbox(&key);
    Ok(Added {
        safety_number: safety_number(&r.node.public_key(), &key),
        contact: r.contact_view(&contact),
    })
}

pub fn messages_impl(
    core: &AppCore,
    contact: &str,
    before: Option<String>,
) -> Result<Vec<MessageView>, String> {
    let r = core.running()?;
    let key = key_from_hex(contact)?;
    let before = match before {
        Some(id) => {
            let id = id_from_hex(&id)?;
            let m = r
                .store
                .message(&id)
                .map_err(err)?
                .ok_or("That message no longer exists.")?;
            Some((m.ts, id))
        }
        None => None,
    };
    let list = r.store.messages(&key, PAGE, before).map_err(err)?;
    Ok(list.iter().map(|m| r.message_view(m)).collect())
}

/// How many files a page of them has, about: a message's files stay together.
const FILES_PAGE: usize = 60;

/// A chat's photos, videos and files, newest first: ones whose name or message has
/// `query` in it, and only photos and videos ("media") or the rest ("file") if `kind` says so.
pub fn files_impl(
    core: &AppCore,
    contact: &str,
    query: &str,
    kind: Option<&str>,
    before: Option<String>,
) -> Result<FilePage, String> {
    let r = core.running()?;
    let key = key_from_hex(contact)?;
    let query = query.trim().to_lowercase();
    let mut at = match before {
        Some(id) => {
            let id = id_from_hex(&id)?;
            let m = r.store.message(&id).map_err(err)?;
            Some((m.ok_or("That message no longer exists.")?.ts, id))
        }
        None => None,
    };
    let mut files = vec![];
    loop {
        let batch = r.store.with_files(&key, FILES_PAGE, at).map_err(err)?;
        for m in &batch {
            let said = m.body.to_lowercase().contains(&query);
            for a in m.attachments.iter().filter(|a| a.is_file()) {
                let v = attachment_view(&r.store, a, m.from_me);
                let of_kind = kind.is_none_or(|k| (k == "file") == (v.kind == "file"));
                if of_kind && (said || a.name.to_lowercase().contains(&query)) {
                    files.push(FileView {
                        file: v,
                        msg: hex::encode(m.id),
                        ts: m.ts,
                        from_me: m.from_me,
                        from: m.from.map(hex::encode),
                    });
                }
            }
            at = Some((m.ts, m.id));
            if files.len() >= FILES_PAGE {
                break;
            }
        }
        let more = !r.store.with_files(&key, 1, at).map_err(err)?.is_empty();
        if !more || files.len() >= FILES_PAGE {
            let next = at.filter(|_| more).map(|(_, id)| hex::encode(id));
            return Ok(FilePage { files, next });
        }
    }
}

pub fn pinned_impl(core: &AppCore, contact: &str) -> Result<Vec<MessageView>, String> {
    let r = core.running()?;
    let key = key_from_hex(contact)?;
    let list = r.store.pinned(&key).map_err(err)?;
    Ok(list.iter().map(|m| r.message_view(m)).collect())
}

pub fn send_impl(
    core: &AppCore,
    contact: &str,
    body: &str,
    reply_to: Option<String>,
    attachments: Vec<String>,
) -> Result<MessageView, String> {
    send_with_preview_impl(core, contact, body, reply_to, attachments, None)
}

/// Sends, with the card fetched for `preview` (a link still in the text), if
/// it's ready; otherwise the message goes without one.
pub fn send_with_preview_impl(
    core: &AppCore,
    contact: &str,
    body: &str,
    reply_to: Option<String>,
    attachments: Vec<String>,
    preview: Option<String>,
) -> Result<MessageView, String> {
    let r = core.running()?;
    let card = preview
        .filter(|url| body.contains(url.as_str()))
        .and_then(|url| r.previews.get(&url));
    let key = key_from_hex(contact)?;
    let body = body.trim();
    let ids = attachments
        .iter()
        .map(|s| att_from_hex(s))
        .collect::<Result<Vec<_>, _>>()?;
    let atts = r.staging.get(&ids)?;
    if body.is_empty() && atts.is_empty() {
        return Err("Message is empty.".into());
    }
    let known = r.store.contact(&key).map_err(err)?.is_some()
        || r.store.group(&key).map_err(err)?.is_some();
    if !known {
        return Err("Unknown contact.".into());
    }
    let reply_to = reply_to.map(|s| id_from_hex(&s)).transpose()?;
    // Files move into the media folder before the message exists, and back if it
    // fails. No sweep may run in between: it would delete them.
    let gate = r.media.hold();
    let mut moved = Vec::new();
    let mut result = Ok(());
    for id in &ids {
        match r.media.adopt(&r.staging.files, id) {
            Ok(()) => moved.push(*id),
            Err(_) => {
                result = Err("A file waiting to be sent went missing. Add it again.".to_string());
                break;
            }
        }
    }
    let sent = result
        .and_then(|()| local_send_trimmed(&r.store, &key, body, reply_to, atts, card).map_err(err));
    let (m, dropped) = match sent {
        Ok(m) => m,
        Err(e) => {
            for id in moved {
                let _ = r.staging.files.adopt(&r.media, &id);
            }
            return Err(e);
        }
    };
    drop(gate);
    r.messenger.report_removed(&key, &dropped);
    r.staging.forget(&ids);
    r.messenger.notify_outbox(&key);
    Ok(r.message_view(&m))
}

// ---- Attachments ------------------------------------------------------------

pub fn upload_begin_impl(core: &AppCore, name: &str, size: u64) -> Result<String, String> {
    core.running()?.staging.upload_begin(name, size)
}

pub fn upload_chunk_impl(
    core: &AppCore,
    id: &str,
    offset: u64,
    data_b64: &str,
) -> Result<(), String> {
    let data = B64
        .decode(data_b64.as_bytes())
        .map_err(|_| "The file didn't arrive in one piece. Try adding it again.".to_string())?;
    core.running()?
        .staging
        .upload_chunk(&att_from_hex(id)?, offset, &data)
}

pub fn upload_finish_impl(core: &AppCore, id: &str) -> Result<Staged, String> {
    core.running()?.staging.upload_finish(&att_from_hex(id)?)
}

pub fn set_poster_impl(
    core: &AppCore,
    id: &str,
    thumb_b64: &str,
    width: u32,
    height: u32,
    duration_ms: Option<u32>,
) -> Result<(), String> {
    let thumb = B64
        .decode(thumb_b64.as_bytes())
        .map_err(|_| "That poster frame isn't a small picture.".to_string())?;
    core.running()?
        .staging
        .set_poster(&att_from_hex(id)?, thumb, width, height, duration_ms)
}

pub fn discard_staged_impl(core: &AppCore, id: &str) -> Result<(), String> {
    core.running()?.staging.discard(&att_from_hex(id)?);
    Ok(())
}

pub fn media_read_impl(
    core: &AppCore,
    msg: &str,
    att: &str,
    offset: u64,
    len: u64,
    thumb: bool,
) -> Result<String, String> {
    let r = core.running()?;
    let bytes = crate::media::read(
        &r.media,
        &r.store,
        &id_from_hex(msg)?,
        &att_from_hex(att)?,
        offset,
        len,
        thumb,
    )?;
    Ok(crate::media::b64(&bytes))
}

pub fn retry_attachment_impl(core: &AppCore, msg: &str, att: &str) -> Result<(), String> {
    let r = core.running()?;
    r.messenger
        .retry_attachment(&id_from_hex(msg)?, &att_from_hex(att)?);
    Ok(())
}

pub fn edit_impl(core: &AppCore, id: &str, body: &str) -> Result<MessageView, String> {
    let r = core.running()?;
    let body = body.trim();
    if body.is_empty() {
        return Err("Message is empty.".into());
    }
    let m = local_edit(&r.store, &id_from_hex(id)?, body).map_err(err)?;
    r.messenger.notify_outbox(&m.contact);
    Ok(r.message_view(&m))
}

pub fn delete_impl(core: &AppCore, id: &str) -> Result<(), String> {
    let r = core.running()?;
    let contact = local_delete(&r.store, &id_from_hex(id)?).map_err(err)?;
    r.messenger.notify_outbox(&contact);
    r.messenger.sweep_media();
    Ok(())
}

pub fn react_impl(core: &AppCore, id: &str, emoji: &str, on: bool) -> Result<MessageView, String> {
    let r = core.running()?;
    let m = local_react(&r.store, &id_from_hex(id)?, emoji, on).map_err(err)?;
    r.messenger.notify_outbox(&m.contact);
    Ok(r.message_view(&m))
}

pub fn pin_impl(core: &AppCore, id: &str, pinned: bool) -> Result<MessageView, String> {
    let r = core.running()?;
    let m = local_pin(&r.store, &id_from_hex(id)?, pinned).map_err(err)?;
    r.messenger.notify_outbox(&m.contact);
    Ok(r.message_view(&m))
}

pub fn set_profile_impl(
    core: &AppCore,
    name: &str,
    avatar_b64: Option<String>,
) -> Result<MeView, String> {
    let r = core.running()?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err("Your name must be 1 to 32 characters.".into());
    }
    let avatar = match avatar_b64 {
        Some(s) => {
            let bytes = B64
                .decode(s.as_bytes())
                .map_err(|_| AvatarError.to_string())?;
            validate_avatar(&bytes).map_err(err)?;
            Some(bytes)
        }
        None => None,
    };
    let profile = Profile {
        name: name.to_string(),
        avatar,
    };
    set_my_profile_and_broadcast(&r.store, &profile).map_err(err)?;
    r.messenger.notify_all();
    r.me()
}

// ---- Tauri wrappers ------------------------------------------------------

#[tauri::command]
pub fn get_state(core: State<'_, AppCore>) -> InitialState {
    get_state_impl(&core)
}

#[tauri::command]
pub fn add_contact(
    core: State<'_, AppCore>,
    code: String,
    nickname: Option<String>,
) -> Result<Added, String> {
    add_contact_impl(&core, &code, nickname)
}

#[tauri::command]
pub fn messages(
    core: State<'_, AppCore>,
    contact: String,
    before: Option<String>,
) -> Result<Vec<MessageView>, String> {
    messages_impl(&core, &contact, before)
}

#[tauri::command]
pub fn files(
    core: State<'_, AppCore>,
    contact: String,
    query: String,
    kind: Option<String>,
    before: Option<String>,
) -> Result<FilePage, String> {
    files_impl(&core, &contact, &query, kind.as_deref(), before)
}

#[tauri::command]
pub fn pinned(core: State<'_, AppCore>, contact: String) -> Result<Vec<MessageView>, String> {
    pinned_impl(&core, &contact)
}

#[tauri::command]
pub fn send(
    core: State<'_, AppCore>,
    contact: String,
    body: String,
    reply_to: Option<String>,
    attachments: Option<Vec<String>>,
    preview: Option<String>,
) -> Result<MessageView, String> {
    send_with_preview_impl(
        &core,
        &contact,
        &body,
        reply_to,
        attachments.unwrap_or_default(),
        preview,
    )
}

pub fn extras_settings_impl(core: &AppCore) -> Result<ExtrasSettings, String> {
    let r = core.running()?;
    Ok(ExtrasSettings {
        link_previews: extras::is_on(&r.store, extras::LINK_PREVIEWS),
        gif_search: extras::is_on(&r.store, extras::GIF_SEARCH),
        gif_available: r.gif_key().is_some(),
    })
}

#[tauri::command]
pub fn extras_settings(core: State<'_, AppCore>) -> Result<ExtrasSettings, String> {
    extras_settings_impl(&core)
}

pub fn set_extras_setting_impl(core: &AppCore, name: &str, on: bool) -> Result<(), String> {
    extras::set(&core.running()?.store, name, on)
}

#[tauri::command]
pub fn set_extras_setting(core: State<'_, AppCore>, name: String, on: bool) -> Result<(), String> {
    set_extras_setting_impl(&core, &name, on)
}

/// The picture of a sent message's link card, as a data URL.
pub fn preview_image_impl(core: &AppCore, msg: &str) -> Result<String, String> {
    let r = core.running()?;
    r.store
        .message(&id_from_hex(msg)?)
        .map_err(|e| e.to_string())?
        .and_then(|m| m.preview?.image)
        .as_deref()
        .and_then(crate::links::image_data_url)
        .ok_or_else(|| "That picture isn't here.".to_string())
}

#[tauri::command]
pub fn preview_image(core: State<'_, AppCore>, msg: String) -> Result<String, String> {
    preview_image_impl(&core, &msg)
}

/// The card for the first link in a message being typed, or `None` (no link,
/// previews off, nothing to show).
pub async fn link_preview_impl(core: &AppCore, text: &str) -> Result<Option<PreviewView>, String> {
    let r = core.running()?;
    if !extras::is_on(&r.store, extras::LINK_PREVIEWS) {
        return Ok(None);
    }
    let Some(url) = crate::links::first_link(text) else {
        return Ok(None);
    };
    let url = url.as_str();
    if let Some(p) = r.previews.get(url) {
        return Ok(Some(PreviewView::from(&p)));
    }
    let fetch = r.fetcher();
    let found = tokio::time::timeout(
        2 * crate::net::FETCH_TIMEOUT,
        crate::links::fetch_preview(fetch.as_ref(), url),
    )
    .await
    .ok()
    .flatten();
    Ok(found.map(|p| {
        let view = PreviewView::from(&p);
        r.previews.put(p);
        view
    }))
}

#[tauri::command]
pub async fn link_preview(
    core: State<'_, AppCore>,
    text: String,
) -> Result<Option<PreviewView>, String> {
    link_preview_impl(&core, &text).await
}

/// Runs blocking work (files, pictures) off the window's thread.
pub(crate) async fn blocking<T: Send + 'static>(
    app: AppHandle,
    f: impl FnOnce(&AppCore) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || f(&app.state::<AppCore>()))
        .await
        .map_err(|_| "Something went wrong. Try again.".to_string())?
}

#[tauri::command]
pub async fn attach_paths(app: AppHandle, paths: Vec<String>) -> Result<Vec<Staged>, String> {
    blocking(app, move |core| {
        let r = core.running()?;
        let mut out = Vec::new();
        for p in paths {
            match r.staging.stage_path(std::path::Path::new(&p)) {
                Ok(s) => out.push(s),
                Err(e) => {
                    for s in &out {
                        let _ = discard_staged_impl(core, &s.id);
                    }
                    return Err(e);
                }
            }
        }
        Ok(out)
    })
    .await
}

#[tauri::command]
pub fn upload_begin(core: State<'_, AppCore>, name: String, size: u64) -> Result<String, String> {
    upload_begin_impl(&core, &name, size)
}

#[tauri::command]
pub async fn upload_chunk(
    app: AppHandle,
    id: String,
    offset: u64,
    data_b64: String,
) -> Result<(), String> {
    blocking(app, move |core| {
        upload_chunk_impl(core, &id, offset, &data_b64)
    })
    .await
}

#[tauri::command]
pub async fn upload_finish(app: AppHandle, id: String) -> Result<Staged, String> {
    blocking(app, move |core| upload_finish_impl(core, &id)).await
}

#[tauri::command]
pub fn set_poster(
    core: State<'_, AppCore>,
    id: String,
    thumb_b64: String,
    width: u32,
    height: u32,
    duration_ms: Option<u32>,
) -> Result<(), String> {
    set_poster_impl(&core, &id, &thumb_b64, width, height, duration_ms)
}

#[tauri::command]
pub fn discard_staged(core: State<'_, AppCore>, id: String) -> Result<(), String> {
    discard_staged_impl(&core, &id)
}

#[tauri::command]
pub fn retry_attachment(core: State<'_, AppCore>, msg: String, att: String) -> Result<(), String> {
    retry_attachment_impl(&core, &msg, &att)
}

/// Asks where to save (Downloads by default) and writes a copy there.
/// False if the person cancelled.
#[tauri::command]
pub async fn save_attachment(app: AppHandle, msg: String, att: String) -> Result<bool, String> {
    use tauri_plugin_dialog::DialogExt;
    let handle = app.clone();
    blocking(app, move |core| {
        let r = core.running()?;
        let (m, a) = (id_from_hex(&msg)?, att_from_hex(&att)?);
        let (_, found) = crate::media::find(&r.store, &m, &a)?;
        let mut dialog = handle.dialog().file().set_file_name(&found.name);
        if let Ok(dir) = handle.path().download_dir() {
            dialog = dialog.set_directory(dir);
        }
        let Some(to) = dialog.blocking_save_file() else {
            return Ok(false);
        };
        let to = to
            .into_path()
            .map_err(|_| "Couldn't save the file there. Try another folder.".to_string())?;
        crate::media::save_to(&r.media, &r.store, &m, &a, &to)?;
        Ok(true)
    })
    .await
}

#[tauri::command]
pub fn edit(core: State<'_, AppCore>, id: String, body: String) -> Result<MessageView, String> {
    edit_impl(&core, &id, &body)
}

#[tauri::command]
pub fn delete(core: State<'_, AppCore>, id: String) -> Result<(), String> {
    delete_impl(&core, &id)
}

#[tauri::command]
pub fn react(
    core: State<'_, AppCore>,
    id: String,
    emoji: String,
    on: bool,
) -> Result<MessageView, String> {
    react_impl(&core, &id, &emoji, on)
}

#[tauri::command]
pub fn pin(core: State<'_, AppCore>, id: String, pinned: bool) -> Result<MessageView, String> {
    pin_impl(&core, &id, pinned)
}

#[tauri::command]
pub fn set_profile(
    core: State<'_, AppCore>,
    name: String,
    avatar_b64: Option<String>,
) -> Result<MeView, String> {
    set_profile_impl(&core, &name, avatar_b64)
}

/// Which chat is on this computer's screen (none while unfocused or a dialog covers it).
/// Showing a chat reads it.
pub fn set_viewing_impl(core: &AppCore, contact: Option<String>) -> Result<(), String> {
    let key = contact.as_deref().map(key_from_hex).transpose()?;
    core.set_viewer(ViewerId::Desktop, key);
    Ok(())
}

/// Marks a chat read on every screen.
pub fn mark_read_impl(core: &AppCore, contact: &str) -> Result<(), String> {
    core.running()?;
    core.mark_read(&key_from_hex(contact)?);
    Ok(())
}

#[tauri::command]
pub fn mark_read(core: State<'_, AppCore>, contact: String) -> Result<(), String> {
    mark_read_impl(&core, &contact)
}

#[tauri::command]
pub fn set_viewing(core: State<'_, AppCore>, contact: Option<String>) -> Result<(), String> {
    set_viewing_impl(&core, contact)
}

#[tauri::command]
pub fn dismiss_first_run(core: State<'_, AppCore>) -> Result<(), String> {
    core.dismiss_first_run()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::UiEventView;
    use std::sync::Arc;
    use yakluu_net::{identity::FailingStore, ContactCode, MemoryStore, NetMode};

    async fn core_in(dir: &std::path::Path) -> AppCore {
        let (core, _rx) = AppCore::start(
            dir,
            &MemoryStore::default(),
            &MemoryStore::default(),
            NetMode::LocalOnlyForTests,
        )
        .await;
        assert_eq!(core.startup_error, None);
        core
    }

    /// A real contact code: a node's public key.
    async fn other_code() -> String {
        let node = yakluu_net::Node::start(rand::random(), NetMode::LocalOnlyForTests)
            .await
            .unwrap();
        ContactCode {
            key: node.public_key(),
        }
        .encode()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn add_own_code_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let mine = get_state_impl(&core).me.unwrap().code;
        let err = add_contact_impl(&core, &mine, None).unwrap_err();
        assert_eq!(err, "That's your own code. Paste your partner's code.");
    }

    /// Tauri runs sync commands on the UI thread, which has no Tokio runtime.
    #[tokio::test(flavor = "multi_thread")]
    async fn commands_work_from_the_ui_thread() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let code = other_code().await;
        std::thread::scope(|s| {
            s.spawn(|| {
                let added = add_contact_impl(&core, &code, Some("Lucía".into())).unwrap();
                let m = send_impl(&core, &added.contact.key, "hola", None, vec![]).unwrap();
                react_impl(&core, &m.id, "👍", true).unwrap();
                pin_impl(&core, &m.id, true).unwrap();
                edit_impl(&core, &m.id, "hola!").unwrap();
                delete_impl(&core, &m.id).unwrap();
                set_profile_impl(&core, "Marco", None).unwrap();
                core.dismiss_first_run().unwrap();
            })
            .join()
            .expect("a command panicked off the runtime");
        });
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn add_duplicate_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let code = other_code().await;
        let added = add_contact_impl(&core, &code, Some("Lucía".into())).unwrap();
        assert_eq!(added.safety_number.len(), 23);
        assert_eq!(added.contact.name, "Lucía");
        let err = add_contact_impl(&core, &code, None).unwrap_err();
        assert_eq!(err, "You've already added this contact.");
        assert_eq!(get_state_impl(&core).contacts.len(), 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn bad_code_uses_contact_error_copy() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        assert!(add_contact_impl(&core, "hello", None).is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn send_empty_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let c = add_contact_impl(&core, &other_code().await, None)
            .unwrap()
            .contact;
        assert_eq!(
            send_impl(&core, &c.key, "   \n ", None, vec![]).unwrap_err(),
            "Message is empty."
        );
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn name_length_enforced() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let msg = "Your name must be 1 to 32 characters.";
        assert_eq!(set_profile_impl(&core, "  ", None).unwrap_err(), msg);
        assert_eq!(
            set_profile_impl(&core, &"a".repeat(33), None).unwrap_err(),
            msg
        );
        let me = set_profile_impl(&core, &"ñ".repeat(32), None).unwrap();
        assert_eq!(me.name, "ñ".repeat(32));
        assert_eq!(get_state_impl(&core).me.unwrap().name, "ñ".repeat(32));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn bad_avatar_rejected_with_copy() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let err = set_profile_impl(&core, "Me", Some("aGVsbG8=".into())).unwrap_err();
        assert_eq!(err, "Profile pictures must be an image under 300 KB.");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn missing_identity_is_not_called_a_missing_database_key() {
        let dir = tempfile::tempdir().unwrap();
        let db_keys = MemoryStore::default();
        drop(core_in_with(dir.path(), &db_keys, &MemoryStore::default()).await);
        // The database key survives; the identity entry is gone.
        let (core, _) = AppCore::start(
            dir.path(),
            &db_keys,
            &MemoryStore::default(),
            NetMode::LocalOnlyForTests,
        )
        .await;
        let err = core.startup_error.unwrap();
        assert!(err.contains("identity"), "{err}");
        assert!(!err.contains("database"), "{err}");
    }

    async fn core_in_with(dir: &std::path::Path, db: &MemoryStore, id: &MemoryStore) -> AppCore {
        let (core, _rx) = AppCore::start(dir, db, id, NetMode::LocalOnlyForTests).await;
        assert_eq!(core.startup_error, None);
        core.shutdown().await;
        core
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn viewing_is_remembered_for_notifications() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let code = other_code().await;
        let added = add_contact_impl(&core, &code, None).unwrap();
        set_viewing_impl(&core, Some(added.contact.key.clone())).unwrap();
        assert!(core.viewing().is_some());
        set_viewing_impl(&core, None).unwrap();
        assert!(core.viewing().is_none());
        assert!(set_viewing_impl(&core, Some("zz".into())).is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn mark_read_clears_and_emits() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let code = other_code().await;
        let added = add_contact_impl(&core, &code, None).unwrap();
        let key = key_from_hex(&added.contact.key).unwrap();
        let mut events = core.subscribe();
        core.on_arrived(&key);
        core.on_arrived(&key);
        assert_eq!(
            events.recv().await.unwrap(),
            UiEventView::Unread {
                contact: added.contact.key.clone(),
                count: 1
            }
        );
        assert_eq!(
            events.recv().await.unwrap(),
            UiEventView::Unread {
                contact: added.contact.key.clone(),
                count: 2
            }
        );
        let r = core.running().unwrap();
        assert_eq!(
            r.contact_view(&r.store.contact(&key).unwrap().unwrap())
                .unread,
            2
        );
        // Opening the chat on the desktop reads it, for every screen.
        set_viewing_impl(&core, Some(added.contact.key.clone())).unwrap();
        assert_eq!(
            events.recv().await.unwrap(),
            UiEventView::Unread {
                contact: added.contact.key.clone(),
                count: 0
            }
        );
        core.on_arrived(&key); // seen while open: not unread
        set_viewing_impl(&core, None).unwrap();
        core.on_arrived(&key);
        assert_eq!(
            events.recv().await.unwrap(),
            UiEventView::Unread {
                contact: added.contact.key.clone(),
                count: 1
            }
        );
        mark_read_impl(&core, &added.contact.key).unwrap();
        assert_eq!(
            events.recv().await.unwrap(),
            UiEventView::Unread {
                contact: added.contact.key.clone(),
                count: 0
            }
        );
        assert!(events.try_recv().is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn startup_error_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(crate::core::DB_FILE);
        std::fs::write(&db, b"existing encrypted data").unwrap();
        let (core, rx) = AppCore::start(
            dir.path(),
            &FailingStore,
            &MemoryStore::default(),
            NetMode::LocalOnlyForTests,
        )
        .await;
        assert!(rx.is_none());
        assert!(core.startup_error.as_deref().unwrap().contains("keychain"));
        assert_eq!(std::fs::read(&db).unwrap(), b"existing encrypted data");
        let state = get_state_impl(&core);
        assert!(state.startup_error.is_some());
        assert!(send_impl(&core, &"00".repeat(32), "hi", None, vec![]).is_err());

        // A key that's simply missing for an existing database is also an error, not a reset.
        let (core, _) = AppCore::start(
            dir.path(),
            &MemoryStore::default(),
            &MemoryStore::default(),
            NetMode::LocalOnlyForTests,
        )
        .await;
        assert!(core.startup_error.is_some());
        assert_eq!(std::fs::read(&db).unwrap(), b"existing encrypted data");
    }

    fn fake_web(core: &AppCore) -> Arc<crate::net::tests::FakeFetch> {
        let f = Arc::new(crate::net::tests::FakeFetch::default());
        f.page(
            "https://e.com/a",
            "text/html",
            r#"<meta property="og:title" content="A page"><meta name="description" content="About">"#,
        );
        core.running().unwrap().set_fetch(f.clone());
        f
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn link_preview_respects_setting() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let f = fake_web(&core);
        assert!(extras_settings_impl(&core).unwrap().link_previews);
        set_extras_setting_impl(&core, "link_previews", false).unwrap();
        assert!(!extras_settings_impl(&core).unwrap().link_previews);
        assert_eq!(
            link_preview_impl(&core, "https://e.com/a").await.unwrap(),
            None
        );
        assert!(f.asked.lock().unwrap().is_empty());
        set_extras_setting_impl(&core, "link_previews", true).unwrap();
        let p = link_preview_impl(&core, "https://e.com/a")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(p.title, "A page");
        assert_eq!(p.description, "About");
        assert!(set_extras_setting_impl(&core, "bogus", true).is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn send_with_preview_url_attaches_cached_preview() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        fake_web(&core);
        let c = add_contact_impl(&core, &other_code().await, None)
            .unwrap()
            .contact;
        link_preview_impl(&core, "https://e.com/a")
            .await
            .unwrap()
            .unwrap();
        let m = send_with_preview_impl(
            &core,
            &c.key,
            "look https://e.com/a",
            None,
            vec![],
            Some("https://e.com/a".into()),
        )
        .unwrap();
        assert_eq!(m.preview.as_ref().unwrap().title, "A page");
        let listed = messages_impl(&core, &c.key, None).unwrap();
        assert_eq!(listed[0].preview, m.preview);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn messages_with_big_previews_fit_a_phone_frame() {
        use yakluu_core::model::{LinkPreview, MAX_PREVIEW_DESC, MAX_PREVIEW_TITLE, MAX_THUMB};
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let c = add_contact_impl(&core, &other_code().await, None)
            .unwrap()
            .contact;
        let r = core.running().unwrap();
        let mut image = vec![0xFF, 0xD8, 0xFF];
        image.resize(MAX_THUMB, 7);
        let mut first = None;
        for i in 0..50 {
            let url = format!("https://e.com/{i}");
            r.previews.put(LinkPreview {
                url: url.clone(),
                title: "t".repeat(MAX_PREVIEW_TITLE),
                description: "d".repeat(MAX_PREVIEW_DESC),
                site: "s".into(),
                image: Some(image.clone()),
                width: Some(1),
                height: Some(1),
            });
            let m = send_with_preview_impl(&core, &c.key, &url, None, vec![], Some(url.clone()))
                .unwrap();
            first.get_or_insert(m.id);
        }
        let page = messages_impl(&core, &c.key, None).unwrap();
        assert_eq!(page.len(), 50);
        let frame = serde_json::to_vec(&page).unwrap();
        assert!(
            frame.len() < yakluu_remote::MAX_FRAME / 2,
            "{} bytes",
            frame.len()
        );
        let p = page[0].preview.as_ref().unwrap();
        assert!(p.has_image && p.image.is_none());
        // The picture is read on its own, when shown.
        let img = preview_image_impl(&core, &first.unwrap()).unwrap();
        assert!(img.starts_with("data:image/jpeg;base64,/9j/"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn send_with_unknown_or_stale_preview_sends_without() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        fake_web(&core);
        let c = add_contact_impl(&core, &other_code().await, None)
            .unwrap()
            .contact;
        let never = Some("https://never.fetched/".to_string());
        let m =
            send_with_preview_impl(&core, &c.key, "https://never.fetched/", None, vec![], never)
                .unwrap();
        assert_eq!(m.preview, None);
        // Fetched, but the link was taken out of the text before sending.
        link_preview_impl(&core, "https://e.com/a")
            .await
            .unwrap()
            .unwrap();
        let m = send_with_preview_impl(
            &core,
            &c.key,
            "no link now",
            None,
            vec![],
            Some("https://e.com/a".into()),
        )
        .unwrap();
        assert_eq!(m.preview, None);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn send_then_messages_lists_it() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let c = add_contact_impl(&core, &other_code().await, None)
            .unwrap()
            .contact;
        let sent = send_impl(&core, &c.key, "  hola <b>x</b>  ", None, vec![]).unwrap();
        assert_eq!(sent.body, "hola <b>x</b>");
        assert!(sent.from_me);
        let list = messages_impl(&core, &c.key, None).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, sent.id);
        assert_eq!(get_state_impl(&core).contacts[0].kept, 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn messages_pages_by_fifty() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let c = add_contact_impl(&core, &other_code().await, None)
            .unwrap()
            .contact;
        for i in 0..60 {
            send_impl(&core, &c.key, &format!("m{i}"), None, vec![]).unwrap();
        }
        let page = messages_impl(&core, &c.key, None).unwrap();
        assert_eq!(page.len(), PAGE);
        assert_eq!(page.last().unwrap().body, "m59");
        let older = messages_impl(&core, &c.key, Some(page[0].id.clone())).unwrap();
        assert_eq!(older.len(), 10);
        assert_eq!(older[0].body, "m0");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn first_run_flag_persists() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        assert!(get_state_impl(&core).first_run);
        core.dismiss_first_run().unwrap();
        assert!(!get_state_impl(&core).first_run);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cold_start_then_restart_keeps_identity_and_messages() {
        let dir = tempfile::tempdir().unwrap();
        let (db_keys, id_keys) = (MemoryStore::default(), MemoryStore::default());
        let start = || AppCore::start(dir.path(), &db_keys, &id_keys, NetMode::LocalOnlyForTests);

        // Cold start: nothing on disk yet.
        assert!(!dir.path().join(crate::core::DB_FILE).exists());
        let (core, rx) = start().await;
        assert!(rx.is_some() && core.startup_error.is_none());
        let first = get_state_impl(&core);
        assert!(first.first_run);
        let c = add_contact_impl(&core, &other_code().await, Some("Lucía".into()))
            .unwrap()
            .contact;
        set_profile_impl(&core, "Marco", None).unwrap();
        let sent = send_impl(&core, &c.key, "te quiero", None, vec![]).unwrap();
        core.dismiss_first_run().unwrap();
        core.shutdown().await;
        drop(core);

        // Restart: same code, contact, name and message; How it works stays dismissed.
        let (core, _rx) = start().await;
        assert_eq!(core.startup_error, None);
        let again = get_state_impl(&core);
        assert_eq!(
            again.me.as_ref().unwrap().code,
            first.me.as_ref().unwrap().code
        );
        assert_eq!(again.me.unwrap().name, "Marco");
        assert!(!again.first_run);
        assert_eq!(again.contacts.len(), 1);
        assert_eq!(again.contacts[0].name, "Lucía");
        let list = messages_impl(&core, &c.key, None).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, sent.id);
        assert_eq!(list[0].status, yakluu_core::MessageStatus::Waiting);
        core.shutdown().await;
    }

    /// Feeds `core`'s call events through the app's handling until `pred` is
    /// seen (or 10 s pass). Returns the effects asked of the shell.
    async fn pump(
        core: &AppCore,
        rx: &mut tokio::sync::mpsc::UnboundedReceiver<yakluu_call::CallEvent>,
        last: &mut yakluu_call::Phase,
        pred: impl Fn(&yakluu_call::CallEvent) -> bool,
    ) -> Vec<crate::calls::Effect> {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let mut effects = Vec::new();
            loop {
                let ev = rx.recv().await.expect("call events");
                effects.extend(crate::calls::handle(core, &ev, last));
                if pred(&ev) {
                    return effects;
                }
            }
        })
        .await
        .expect("call event in time")
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn cold_start_calls_between_two_cores() {
        use crate::calls::{self, Effect};
        use yakluu_call::{CallEvent, Phase};
        let (da, db) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = core_in(da.path()).await;
        let b = core_in(db.path()).await;
        let (ra, rb) = (a.running().unwrap(), b.running().unwrap());
        let a_code = ra.node.my_code().encode();
        let b_code = rb.node.my_code().encode();
        let bc = add_contact_impl(&a, &b_code, Some("Sofía".into()))
            .unwrap()
            .contact;
        let ac = add_contact_impl(&b, &a_code, Some("Pablo".into()))
            .unwrap()
            .contact;
        let (bk, ak) = (rb.node.public_key(), ra.node.public_key());
        let (a_addr, b_addr) = (
            ra.node.local_addr_for_tests().await,
            rb.node.local_addr_for_tests().await,
        );
        ra.calls.set_addr_hint_for_tests(bk, b_addr.clone());
        rb.calls.set_addr_hint_for_tests(ak, a_addr.clone());
        // Calls start only while the chat link is up.
        ra.messenger.set_addr_hint_for_tests(bk, b_addr);
        rb.messenger.set_addr_hint_for_tests(ak, a_addr);
        ra.messenger.notify_outbox(&bk);
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            while ra.messenger.state(&bk) == yakluu_core::messenger::ConnState::Offline {
                tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            }
        })
        .await
        .expect("chat link up");
        let mut a_rx = ra.take_call_events().unwrap();
        let mut b_rx = rb.take_call_events().unwrap();
        let (mut a_last, mut b_last) = (Phase::Idle, Phase::Idle);
        let phase =
            |p: Phase| move |e: &CallEvent| matches!(e, CallEvent::Changed(v) if v.phase == p);

        calls::start_impl(&a, &bc.key).await.unwrap();
        let fx = pump(&b, &mut b_rx, &mut b_last, phase(Phase::Incoming)).await;
        assert!(fx.contains(&Effect::Ring { peer: ak }), "{fx:?}");
        calls::accept_impl(&b).unwrap();
        let fx = pump(&a, &mut a_rx, &mut a_last, phase(Phase::Active)).await;
        assert!(fx.contains(&Effect::Started), "{fx:?}");
        pump(&b, &mut b_rx, &mut b_last, phase(Phase::Active)).await;
        calls::leave_impl(&a);
        let ended = |e: &CallEvent| matches!(e, CallEvent::Ended { .. });
        let fx = pump(&a, &mut a_rx, &mut a_last, ended).await;
        assert!(fx.contains(&Effect::Stopped), "{fx:?}");
        pump(&b, &mut b_rx, &mut b_last, ended).await;
        let la = calls::lines_impl(&a, &bc.key).unwrap();
        let lb = calls::lines_impl(&b, &ac.key).unwrap();
        assert_eq!(la.len(), 1);
        assert_eq!(lb.len(), 1);
        assert_eq!(la[0].kind, yakluu_core::CallLineKind::Call);
        assert_eq!(lb[0].kind, yakluu_core::CallLineKind::Call);

        // A missed call: a line, an unread, and the shell is told.
        calls::start_impl(&a, &bc.key).await.unwrap();
        pump(&b, &mut b_rx, &mut b_last, phase(Phase::Incoming)).await;
        calls::leave_impl(&a);
        let fx = pump(&b, &mut b_rx, &mut b_last, ended).await;
        assert!(fx.contains(&Effect::Missed { peer: ak }), "{fx:?}");
        let lb = calls::lines_impl(&b, &ac.key).unwrap();
        assert_eq!(lb.last().unwrap().kind, yakluu_core::CallLineKind::Missed);
        assert_eq!(b.unread_total(), 1);

        // Quitting mid-call still leaves this side's line.
        calls::start_impl(&a, &bc.key).await.unwrap();
        pump(&b, &mut b_rx, &mut b_last, phase(Phase::Incoming)).await;
        calls::accept_impl(&b).unwrap();
        pump(&a, &mut a_rx, &mut a_last, phase(Phase::Active)).await;
        let before = calls::lines_impl(&a, &bc.key).unwrap().len();
        a.shutdown().await;
        let la = calls::lines_impl(&a, &bc.key).unwrap();
        assert_eq!(la.len(), before + 1);
        assert_eq!(la.last().unwrap().kind, yakluu_core::CallLineKind::Call);
        b.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn call_start_says_who_is_offline() {
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let c = add_contact_impl(&core, &other_code().await, Some("Sofía".into()))
            .unwrap()
            .contact;
        let err = crate::calls::start_impl(&core, &c.key).await.unwrap_err();
        assert_eq!(err, "Sofía is offline");
        core.shutdown().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn ui_json_matches_frontend_types() {
        use crate::core::UiEventView;
        let dir = tempfile::tempdir().unwrap();
        let core = core_in(dir.path()).await;
        let c = add_contact_impl(&core, &other_code().await, None)
            .unwrap()
            .contact;
        let m = send_impl(&core, &c.key, "hi", None, vec![]).unwrap();
        let keys = |v: serde_json::Value| {
            let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
            k.sort();
            k
        };
        // These key lists mirror src/lib/types.ts and tests/mock-backend.js.
        assert_eq!(
            keys(serde_json::to_value(&m).unwrap()),
            [
                "attachments",
                "body",
                "contact",
                "edited",
                "emojis",
                "from",
                "from_me",
                "game",
                "id",
                "pinned",
                "preview",
                "reactions",
                "reply_to",
                "status",
                "ts",
                "waiting_for"
            ]
        );
        assert_eq!(
            keys(serde_json::to_value(&c).unwrap()),
            [
                "avatar_b64",
                "code",
                "kept",
                "key",
                "name",
                "safety_number",
                "state",
                "unread"
            ]
        );
        assert_eq!(
            keys(serde_json::to_value(get_state_impl(&core)).unwrap()),
            [
                "contacts",
                "first_run",
                "groups",
                "me",
                "startup_error",
                "warning"
            ]
        );
        let g = crate::groups::group_create_impl(&core, "Map team", &[c.key]).unwrap();
        assert_eq!(
            keys(serde_json::to_value(&g).unwrap()),
            ["active", "id", "kept", "members", "mine", "name", "past", "unread"]
        );
        assert_eq!(
            keys(serde_json::to_value(&g.members[0]).unwrap()),
            ["avatar_b64", "code", "key", "me", "name", "owner", "state"]
        );
        let ev = serde_json::to_value(UiEventView::GroupGone { id: "a".into() }).unwrap();
        assert_eq!(ev, serde_json::json!({"type": "group_gone", "id": "a"}));
        let ev = serde_json::to_value(UiEventView::MessageRemoved {
            contact: "a".into(),
            id: "b".into(),
        })
        .unwrap();
        assert_eq!(
            ev,
            serde_json::json!({"type": "message_removed", "contact": "a", "id": "b"})
        );
        let ev = serde_json::to_value(UiEventView::Connection {
            contact: "a".into(),
            state: yakluu_core::messenger::ConnState::Relay,
        })
        .unwrap();
        assert_eq!(
            ev,
            serde_json::json!({"type": "connection", "contact": "a", "state": "relay"})
        );
        let ev = serde_json::to_value(UiEventView::Progress {
            contact: "a".into(),
            msg: "b".into(),
            att: "c".into(),
            done: 1,
            total: 2,
        })
        .unwrap();
        assert_eq!(
            ev,
            serde_json::json!({"type": "progress", "contact": "a", "msg": "b", "att": "c", "done": 1, "total": 2})
        );
        let av = crate::media::AttachmentView {
            id: "a".into(),
            name: "n".into(),
            mime: "image/png".into(),
            size: 1,
            kind: "image".into(),
            state: yakluu_core::AttState::Fetching,
            has_thumb: true,
            width: Some(1),
            height: None,
            duration_ms: None,
        };
        let av = serde_json::to_value(av).unwrap();
        assert_eq!(
            keys(av.clone()),
            [
                "duration_ms",
                "has_thumb",
                "height",
                "id",
                "kind",
                "mime",
                "name",
                "size",
                "state",
                "width"
            ]
        );
        assert_eq!(av["state"], "fetching");
        let ev = serde_json::to_value(UiEventView::Message {
            message: Box::new(m),
        })
        .unwrap();
        assert_eq!(ev["type"], "message");
        assert_eq!(ev["message"]["status"], "waiting");
    }
}
