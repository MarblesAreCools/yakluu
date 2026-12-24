//! Group chats: the commands to make and change them, and how they look to the page.

use serde::Serialize;
use tauri::State;
use yakluu_core::group::{self, Group, GroupId, Standing};
use yakluu_core::messenger::{ConnState, UiEvent};
use yakluu_core::{Contact, Key, Store};
use yakluu_net::ContactCode;

use crate::commands::key_from_hex;
use crate::core::{b64, display_name, short_code, AppCore, Running, UiEventView};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PersonView {
    pub key: String,
    /// What I call them, or else what they call themselves.
    pub name: String,
    pub avatar_b64: Option<String>,
    pub state: ConnState,
    pub me: bool,
    pub owner: bool,
    /// For adding them as a contact, unless they are one.
    pub code: Option<String>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct GroupView {
    pub id: String,
    pub name: String,
    pub members: Vec<PersonView>,
    /// People who left, for the names on their messages.
    pub past: Vec<PersonView>,
    /// I made it, so I decide who's in.
    pub mine: bool,
    /// False once I left or was taken out: there's only the history.
    pub active: bool,
    pub kept: usize,
    pub unread: u32,
}

fn name_in(g: &Group, key: &Key, contact: Option<&Contact>) -> String {
    let own = || g.name_of(key).map(str::to_string);
    match contact {
        Some(c) if c.nickname.is_some() || c.name.is_some() => display_name(c),
        _ => own().unwrap_or_else(|| short_code(key)),
    }
}

/// Who a notification about `ev` is from: "Sofía", or "Sofía (Map team)".
pub fn arrival_name(store: &Store, ev: &UiEvent) -> String {
    let find = || {
        let chat = crate::core::arrival(ev)?;
        let Some(g) = store.group(&chat).ok()? else {
            return store.contact(&chat).ok()?.map(|c| display_name(&c));
        };
        let UiEvent::Arrived { id, .. } = ev else {
            return None;
        };
        let from = store.message(id).ok()??.from?;
        let contact = store.contact(&from).ok()?;
        Some(format!(
            "{} ({})",
            name_in(&g, &from, contact.as_ref()),
            g.name
        ))
    };
    find().unwrap_or_else(|| "your contact".into())
}

impl Running {
    pub fn group_view(&self, g: &Group) -> GroupView {
        let me = self.node.public_key();
        let person = |key: &Key| {
            let contact = self.store.contact(key).ok().flatten();
            let mine = || self.store.my_profile().ok();
            PersonView {
                key: hex::encode(key),
                name: if *key == me {
                    mine().map(|p| p.name).unwrap_or_default()
                } else {
                    name_in(g, key, contact.as_ref())
                },
                avatar_b64: if *key == me {
                    mine().and_then(|p| b64(&p.avatar))
                } else {
                    contact.as_ref().and_then(|c| b64(&c.avatar))
                },
                state: self.messenger.state(key),
                me: *key == me,
                owner: *key == g.owner,
                code: (*key != me && contact.is_none()).then(|| ContactCode { key: *key }.encode()),
            }
        };
        GroupView {
            id: hex::encode(g.id),
            name: g.name.clone(),
            members: g.members.iter().map(|m| person(&m.key)).collect(),
            past: g.past.iter().map(|m| person(&m.key)).collect(),
            mine: g.owner == me,
            active: g.standing == Standing::In,
            kept: self.store.count_unpinned(&g.id).unwrap_or(0),
            unread: self.unread(&g.id),
        }
    }

    pub fn group_views(&self) -> Vec<GroupView> {
        let all = self.store.groups().unwrap_or_default();
        all.iter().map(|g| self.group_view(g)).collect()
    }
}

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn keys(list: &[String]) -> Result<Vec<Key>, String> {
    list.iter().map(|k| key_from_hex(k)).collect()
}

/// Tells the people in it, and every screen.
fn changed(core: &AppCore, g: &Group) -> Result<GroupView, String> {
    let r = core.running()?;
    r.messenger.notify_all();
    let view = r.group_view(g);
    core.publish(UiEventView::Group {
        group: view.clone(),
    });
    Ok(view)
}

pub fn group_create_impl(
    core: &AppCore,
    name: &str,
    members: &[String],
) -> Result<GroupView, String> {
    let g = group::create(&core.running()?.store, name, &keys(members)?).map_err(err)?;
    changed(core, &g)
}

pub fn group_rename_impl(core: &AppCore, id: &str, name: &str) -> Result<GroupView, String> {
    let g = group::rename(&core.running()?.store, &key_from_hex(id)?, name).map_err(err)?;
    changed(core, &g)
}

pub fn group_add_impl(core: &AppCore, id: &str, members: &[String]) -> Result<GroupView, String> {
    let g = group::add(&core.running()?.store, &key_from_hex(id)?, &keys(members)?).map_err(err)?;
    changed(core, &g)
}

pub fn group_remove_impl(core: &AppCore, id: &str, member: &str) -> Result<GroupView, String> {
    let r = core.running()?;
    let (g, done) =
        group::remove(&r.store, &key_from_hex(id)?, &key_from_hex(member)?).map_err(err)?;
    // Messages only they were still waiting for.
    for id in done {
        if let Some(m) = r.store.message(&id).map_err(err)? {
            core.publish(UiEventView::Message {
                message: Box::new(r.message_view(&m)),
            });
        }
    }
    changed(core, &g)
}

pub fn group_leave_impl(core: &AppCore, id: &str) -> Result<GroupView, String> {
    let g = group::leave(&core.running()?.store, &key_from_hex(id)?).map_err(err)?;
    changed(core, &g)
}

/// Deletes a group I'm no longer in from this computer, messages and all.
pub fn group_hide_impl(core: &AppCore, id: &str) -> Result<(), String> {
    let r = core.running()?;
    let key: GroupId = key_from_hex(id)?;
    group::hide(&r.store, &key).map_err(err)?;
    r.messenger.sweep_media();
    core.publish(UiEventView::GroupGone { id: id.into() });
    Ok(())
}

#[tauri::command]
pub fn group_create(
    core: State<'_, AppCore>,
    name: String,
    members: Vec<String>,
) -> Result<GroupView, String> {
    group_create_impl(&core, &name, &members)
}

#[tauri::command]
pub fn group_rename(
    core: State<'_, AppCore>,
    id: String,
    name: String,
) -> Result<GroupView, String> {
    group_rename_impl(&core, &id, &name)
}

#[tauri::command]
pub fn group_add(
    core: State<'_, AppCore>,
    id: String,
    members: Vec<String>,
) -> Result<GroupView, String> {
    group_add_impl(&core, &id, &members)
}

#[tauri::command]
pub fn group_remove(
    core: State<'_, AppCore>,
    id: String,
    member: String,
) -> Result<GroupView, String> {
    group_remove_impl(&core, &id, &member)
}

#[tauri::command]
pub fn group_leave(core: State<'_, AppCore>, id: String) -> Result<GroupView, String> {
    group_leave_impl(&core, &id)
}

#[tauri::command]
pub fn group_hide(core: State<'_, AppCore>, id: String) -> Result<(), String> {
    group_hide_impl(&core, &id)
}
