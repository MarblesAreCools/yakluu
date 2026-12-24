//! Games in chats, for the page: it knows the rules, this passes on the moves.

use serde::Serialize;
use tauri::State;
use yakluu_core::game::{self, Move};
use yakluu_core::Store;

use crate::commands::{id_from_hex, key_from_hex};
use crate::core::{AppCore, MessageView, UiEventView};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct MoveView {
    pub who: String,
    pub n: u32,
    pub data: String,
}

/// Everyone goes by their key, me too: players are listed that way.
pub fn move_view(store: &Store, m: &Move) -> MoveView {
    let who = m.author.or_else(|| store.me()).unwrap_or_default();
    MoveView {
        who: hex::encode(who),
        n: m.n,
        data: m.data.clone(),
    }
}

/// `text`: what an app that doesn't know games shows.
pub fn game_start_impl(
    core: &AppCore,
    contact: &str,
    text: &str,
    start: &str,
) -> Result<MessageView, String> {
    let r = core.running()?;
    let key = key_from_hex(contact)?;
    let err = |e: yakluu_core::StoreError| e.to_string();
    if r.store.contact(&key).map_err(err)?.is_none() && r.store.group(&key).map_err(err)?.is_none()
    {
        return Err("Unknown contact.".into());
    }
    let (m, removed) = game::local_start(&r.store, &key, text, start).map_err(|e| e.to_string())?;
    r.messenger.report_removed(&key, &removed);
    r.messenger.notify_outbox(&key);
    let view = r.message_view(&m);
    core.publish(UiEventView::Message {
        message: Box::new(view.clone()),
    });
    Ok(view)
}

pub fn game_move_impl(core: &AppCore, id: &str, n: u32, data: &str) -> Result<(), String> {
    let r = core.running()?;
    let id = id_from_hex(id)?;
    let m = game::local_move(&r.store, &id, n, data).map_err(|e| e.to_string())?;
    r.messenger.notify_outbox(&m.contact);
    let mv = Move {
        author: None,
        n,
        data: data.to_string(),
    };
    core.publish(UiEventView::Move {
        game: hex::encode(id),
        mv: move_view(&r.store, &mv),
    });
    Ok(())
}

pub fn game_moves_impl(core: &AppCore, id: &str) -> Result<Vec<MoveView>, String> {
    let r = core.running()?;
    let moves = r.store.moves(&id_from_hex(id)?);
    let moves = moves.map_err(|e| e.to_string())?;
    Ok(moves.iter().map(|m| move_view(&r.store, m)).collect())
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct GameItem {
    pub id: String,
    pub start: String,
    /// How many since it began.
    pub moves: u32,
}

/// The games in a chat, newest first.
pub fn game_list_impl(core: &AppCore, contact: &str) -> Result<Vec<GameItem>, String> {
    let games = core.running()?.store.games(&key_from_hex(contact)?);
    let item = |(id, start, moves): (_, _, _)| GameItem {
        id: hex::encode::<[u8; 16]>(id),
        start,
        moves,
    };
    Ok(games
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(item)
        .collect())
}

pub fn game_play_impl(core: &AppCore, id: &str, data: &str) -> Result<(), String> {
    core.running()?.messenger.play(&id_from_hex(id)?, data);
    Ok(())
}

#[tauri::command]
pub fn game_start(
    core: State<'_, AppCore>,
    contact: String,
    text: String,
    start: String,
) -> Result<MessageView, String> {
    game_start_impl(&core, &contact, &text, &start)
}

#[tauri::command]
pub fn game_move(core: State<'_, AppCore>, id: String, n: u32, data: String) -> Result<(), String> {
    game_move_impl(&core, &id, n, &data)
}

#[tauri::command]
pub fn game_moves(core: State<'_, AppCore>, id: String) -> Result<Vec<MoveView>, String> {
    game_moves_impl(&core, &id)
}

#[tauri::command]
pub fn game_list(core: State<'_, AppCore>, contact: String) -> Result<Vec<GameItem>, String> {
    game_list_impl(&core, &contact)
}

#[tauri::command]
pub fn game_play(core: State<'_, AppCore>, id: String, data: String) -> Result<(), String> {
    game_play_impl(&core, &id, &data)
}
