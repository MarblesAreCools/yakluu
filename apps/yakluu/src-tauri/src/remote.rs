//! Paired phones drive this computer over `yakluu/remote/1`.
//!
//! A phone is a remote control for its own computer: it asks the computer to
//! run a short list of commands and receives the same UI events as this window.
//! Only paired phones get in, except while a pairing offer (QR code) is live.

use std::collections::HashMap;
use std::ops::Deref;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;
use yakluu_core::{Key, Store};
use yakluu_net::{Connection, Node, RecvStream, SendStream};
use yakluu_remote::{read_frame, write_reply, Frame, PairingCode, PROTOCOL_VERSION, REMOTE_ALPN};

use crate::commands;
use crate::core::{AppCore, UiEventView};
use crate::games;
use crate::unread::ViewerId;

/// How long a pairing code works.
pub const PAIRING_TTL: Duration = Duration::from_secs(10 * 60);
/// How long a phone has to say hello (and show its code) after connecting.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
/// Frames waiting for a phone; past this it's too far behind and is hung up.
const OUTBOX: usize = 256;
/// How long a refusal waits for the phone to read it before hanging up.
const DENIED_LINGER: Duration = Duration::from_secs(3);
const MAX_DEVICE_NAME: usize = 40;
const REMOVED_CODE: u32 = 4;
const REMOVED_REASON: &[u8] = b"removed";

/// The only commands a phone may run.
pub const ALLOWED: &[&str] = &[
    "get_state",
    "messages",
    "pinned",
    "files",
    "send",
    "edit",
    "delete",
    "react",
    "pin",
    "set_profile",
    "set_viewing",
    "mark_read",
    "push_subscribe",
    "upload_begin",
    "upload_chunk",
    "upload_finish",
    "set_poster",
    "discard_staged",
    "media_read",
    "preview_image",
    "custom_emojis",
    "emoji_image",
    "retry_attachment",
    "call_lines",
    "vault_lines",
    "game_start",
    "game_move",
    "game_moves",
    "game_list",
    "game_play",
];

const NOT_ALLOWED: &str = "YaKluu on your phone can't do that. Use your computer.";
const MALFORMED: &str = "That request didn't make sense to your computer.";
const NOT_PAIRED: &str =
    "This phone isn't paired with your computer. On your computer, open Settings → Phones → Pair a phone.";
const CODE_EXPIRED: &str =
    "That pairing code has expired or was already used. On your computer, open Settings → Phones → Pair a phone to get a new one.";
const WRONG_VERSION: &str =
    "YaKluu on your computer and on this phone are different versions. Update YaKluu on your computer; this phone reconnects by itself.";

struct Offer {
    secret: [u8; 16],
    expires: Instant,
}

/// Pairing offer and connected phones.
#[derive(Default)]
pub struct Remote {
    offer: Arc<Mutex<Option<Offer>>>,
    live: Mutex<HashMap<Key, Connection>>,
    incoming: Mutex<Option<mpsc::UnboundedReceiver<(Key, Connection)>>>,
}

fn offer_live(offer: &Mutex<Option<Offer>>) -> bool {
    offer
        .lock()
        .expect("offer lock")
        .as_ref()
        .is_some_and(|o| o.expires > Instant::now())
}

/// Compares without stopping at the first difference.
fn same_secret(a: &[u8; 16], b: &[u8; 16]) -> bool {
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl Remote {
    /// Sends phone connections on `node` here. Only paired phones get through,
    /// or anyone while a pairing offer is live (they must then show the code).
    pub fn listen(&self, node: &Node, store: Arc<Store>) {
        let offer = self.offer.clone();
        let rx = node.route(REMOTE_ALPN, move |k| {
            // A store error lets the handshake decide: it turns the phone away
            // for now without unpairing it.
            store.is_device(k).unwrap_or(true) || offer_live(&offer)
        });
        *self.incoming.lock().expect("incoming lock") = Some(rx);
    }

    /// Uses up the offer if `secret` matches it and it hasn't expired.
    fn redeem(&self, secret: &[u8; 16]) -> bool {
        let mut offer = self.offer.lock().expect("offer lock");
        let ok = offer
            .as_ref()
            .is_some_and(|o| o.expires > Instant::now() && same_secret(&o.secret, secret));
        if ok {
            *offer = None;
        }
        ok
    }

    fn is_online(&self, key: &Key) -> bool {
        self.live.lock().expect("live lock").contains_key(key)
    }

    /// Hangs up on `key`'s phone, if it's connected.
    fn cut_off(&self, key: &Key) {
        if let Some(conn) = self.live.lock().expect("live lock").remove(key) {
            conn.close(REMOVED_CODE.into(), REMOVED_REASON);
        }
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ---- Commands for this window ------------------------------------------------

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct PairOffer {
    /// The text in the QR code, also shown for copying.
    pub code: String,
    pub qr_svg: String,
    /// Unix milliseconds.
    pub expires_at: i64,
    /// This computer's short ID ("ABCD 1234"); the phone shows it before pairing.
    pub computer_id: String,
}

/// A short name for a computer's key that people compare by eye; the phone
/// app computes the same (yakluu_client::computer_id).
pub fn computer_id(key: &Key) -> String {
    let h = hex::encode_upper(&key[..4]);
    format!("{} {}", &h[..4], &h[4..])
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct DeviceView {
    pub key: String,
    pub name: String,
    pub added_at: i64,
    pub online: bool,
}

/// Starts a pairing offer, replacing any earlier one.
pub fn pair_start_impl(core: &AppCore) -> Result<PairOffer, String> {
    pair_start_for(core, PAIRING_TTL)
}

/// `pair_start_impl` with a chosen lifetime, for tests.
pub fn pair_start_for(core: &AppCore, ttl: Duration) -> Result<PairOffer, String> {
    let r = core.running()?;
    let secret: [u8; 16] = rand::random();
    let code = PairingCode {
        computer: r.node.public_key(),
        secret,
    }
    .to_text();
    let qr = qrcode::QrCode::with_error_correction_level(code.as_bytes(), qrcode::EcLevel::M)
        .map_err(|e| e.to_string())?;
    let qr_svg = qr
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(240, 240)
        .quiet_zone(true)
        .build();
    *core.remote.offer.lock().expect("offer lock") = Some(Offer {
        secret,
        expires: Instant::now() + ttl,
    });
    Ok(PairOffer {
        code,
        qr_svg,
        expires_at: now_ms() + ttl.as_millis() as i64,
        computer_id: computer_id(&r.node.public_key()),
    })
}

pub fn pair_cancel_impl(core: &AppCore) {
    *core.remote.offer.lock().expect("offer lock") = None;
}

pub fn devices_impl(core: &AppCore) -> Result<Vec<DeviceView>, String> {
    let r = core.running()?;
    let devices = r.store.devices().map_err(|e| e.to_string())?;
    Ok(devices
        .into_iter()
        .map(|d| DeviceView {
            key: hex::encode(d.key),
            name: d.name,
            added_at: d.added_at,
            online: core.remote.is_online(&d.key),
        })
        .collect())
}

/// Forgets a phone and hangs up on it at once.
pub fn remove_device_impl(core: &AppCore, key: &str) -> Result<(), String> {
    let r = core.running()?;
    let key = commands::key_from_hex(key)?;
    r.store.remove_device(&key).map_err(|e| e.to_string())?;
    core.remote.cut_off(&key);
    core.set_viewer(ViewerId::Device(key), None);
    core.publish(UiEventView::Devices);
    Ok(())
}

// ---- What a phone may run ----------------------------------------------------

#[derive(Deserialize)]
struct ContactArg {
    contact: String,
}

#[derive(Deserialize)]
struct FilesArgs {
    contact: String,
    query: String,
    kind: Option<String>,
    before: Option<String>,
}

#[derive(Deserialize)]
struct MessagesArgs {
    contact: String,
    before: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendArgs {
    contact: String,
    body: String,
    reply_to: Option<String>,
    #[serde(default)]
    attachments: Vec<String>,
}

#[derive(Deserialize)]
struct EditArgs {
    id: String,
    body: String,
}

#[derive(Deserialize)]
struct MsgArg {
    msg: String,
}

#[derive(Deserialize)]
struct HashArg {
    hash: String,
}

#[derive(Deserialize)]
struct IdArg {
    id: String,
}

#[derive(Deserialize)]
struct ReactArgs {
    id: String,
    emoji: String,
    on: bool,
}

#[derive(Deserialize)]
struct PinArgs {
    id: String,
    pinned: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProfileArgs {
    name: String,
    avatar_b64: Option<String>,
}

#[derive(Deserialize)]
struct ViewingArgs {
    contact: Option<String>,
}

#[derive(Deserialize)]
struct PushArgs {
    /// The browser's PushSubscription as JSON, or null to stop pushes.
    subscription: Option<Value>,
}

#[derive(Deserialize)]
struct UploadBeginArgs {
    name: String,
    size: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadChunkArgs {
    id: String,
    offset: u64,
    data_b64: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PosterArgs {
    id: String,
    thumb_b64: String,
    width: u32,
    height: u32,
    duration_ms: Option<u32>,
}

#[derive(Deserialize)]
struct MediaReadArgs {
    msg: String,
    att: String,
    offset: u64,
    len: u64,
    thumb: bool,
}

#[derive(Deserialize)]
struct AttArgs {
    msg: String,
    att: String,
}

fn args<T: DeserializeOwned>(v: Value) -> Result<T, String> {
    serde_json::from_value(v).map_err(|_| MALFORMED.to_string())
}

fn out<T: Serialize>(v: T) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

#[derive(Deserialize)]
struct GameStartArgs {
    contact: String,
    text: String,
    start: String,
}

#[derive(Deserialize)]
struct GameMoveArgs {
    id: String,
    n: u32,
    data: String,
}

#[derive(Deserialize)]
struct GamePlayArgs {
    id: String,
    data: String,
}

/// Runs a phone's request, if it's on the allowlist. Arguments are named as the
/// window names them.
pub fn dispatch(core: &AppCore, device: &Key, cmd: &str, a: Value) -> Result<Value, String> {
    if !ALLOWED.contains(&cmd) {
        return Err(NOT_ALLOWED.to_string());
    }
    match cmd {
        "get_state" => out(commands::get_state_impl(core)),
        "messages" => {
            let x: MessagesArgs = args(a)?;
            out(commands::messages_impl(core, &x.contact, x.before)?)
        }
        "pinned" => {
            let x: ContactArg = args(a)?;
            out(commands::pinned_impl(core, &x.contact)?)
        }
        "files" => {
            let x: FilesArgs = args(a)?;
            let page =
                commands::files_impl(core, &x.contact, &x.query, x.kind.as_deref(), x.before)?;
            out(page)
        }
        "send" => {
            let x: SendArgs = args(a)?;
            out(commands::send_impl(
                core,
                &x.contact,
                &x.body,
                x.reply_to,
                x.attachments,
            )?)
        }
        "edit" => {
            let x: EditArgs = args(a)?;
            out(commands::edit_impl(core, &x.id, &x.body)?)
        }
        "delete" => {
            let x: IdArg = args(a)?;
            out(commands::delete_impl(core, &x.id)?)
        }
        "react" => {
            let x: ReactArgs = args(a)?;
            out(commands::react_impl(core, &x.id, &x.emoji, x.on)?)
        }
        "pin" => {
            let x: PinArgs = args(a)?;
            out(commands::pin_impl(core, &x.id, x.pinned)?)
        }
        "set_profile" => {
            let x: ProfileArgs = args(a)?;
            out(commands::set_profile_impl(core, &x.name, x.avatar_b64)?)
        }
        "set_viewing" => {
            let x: ViewingArgs = args(a)?;
            let contact = x.contact.map(|c| commands::key_from_hex(&c)).transpose()?;
            core.set_viewer(ViewerId::Device(*device), contact);
            out(())
        }
        "mark_read" => {
            let x: ContactArg = args(a)?;
            out(commands::mark_read_impl(core, &x.contact)?)
        }
        "upload_begin" => {
            let x: UploadBeginArgs = args(a)?;
            out(commands::upload_begin_impl(core, &x.name, x.size)?)
        }
        "upload_chunk" => {
            let x: UploadChunkArgs = args(a)?;
            out(commands::upload_chunk_impl(
                core,
                &x.id,
                x.offset,
                &x.data_b64,
            )?)
        }
        "upload_finish" => {
            let x: IdArg = args(a)?;
            out(commands::upload_finish_impl(core, &x.id)?)
        }
        "set_poster" => {
            let x: PosterArgs = args(a)?;
            out(commands::set_poster_impl(
                core,
                &x.id,
                &x.thumb_b64,
                x.width,
                x.height,
                x.duration_ms,
            )?)
        }
        "discard_staged" => {
            let x: IdArg = args(a)?;
            out(commands::discard_staged_impl(core, &x.id)?)
        }
        "media_read" => {
            let x: MediaReadArgs = args(a)?;
            out(commands::media_read_impl(
                core, &x.msg, &x.att, x.offset, x.len, x.thumb,
            )?)
        }
        "preview_image" => {
            let x: MsgArg = args(a)?;
            out(commands::preview_image_impl(core, &x.msg)?)
        }
        "custom_emojis" => {
            let x: ContactArg = args(a)?;
            out(crate::emojis::custom_emojis_impl(core, &x.contact)?)
        }
        "vault_lines" => {
            let x: ContactArg = args(a)?;
            out(crate::vault::vault_lines_impl(core, &x.contact)?)
        }
        "game_start" => {
            let x: GameStartArgs = args(a)?;
            out(games::game_start_impl(core, &x.contact, &x.text, &x.start)?)
        }
        "game_move" => {
            let x: GameMoveArgs = args(a)?;
            out(games::game_move_impl(core, &x.id, x.n, &x.data)?)
        }
        "game_moves" => {
            let x: IdArg = args(a)?;
            out(games::game_moves_impl(core, &x.id)?)
        }
        "game_list" => {
            let x: ContactArg = args(a)?;
            out(games::game_list_impl(core, &x.contact)?)
        }
        "game_play" => {
            let x: GamePlayArgs = args(a)?;
            out(games::game_play_impl(core, &x.id, &x.data)?)
        }
        "emoji_image" => {
            let x: HashArg = args(a)?;
            out(crate::emojis::emoji_image_impl(core, &x.hash)?)
        }
        "retry_attachment" => {
            let x: AttArgs = args(a)?;
            out(commands::retry_attachment_impl(core, &x.msg, &x.att)?)
        }
        "push_subscribe" => {
            let x: PushArgs = args(a)?;
            let r = core.running()?;
            let sub = x.subscription.map(|s| s.to_string());
            r.store
                .set_push(device, sub.as_deref())
                .map_err(|e| e.to_string())?;
            out(())
        }
        _ => Err(NOT_ALLOWED.to_string()),
    }
}

// ---- Connections -------------------------------------------------------------

/// Serves phone connections until the node shuts down. `core` is anything that
/// leads to the app's core: an `Arc` in tests, the app handle in the app.
pub async fn serve<C>(core: C)
where
    C: Deref<Target = AppCore> + Clone + Send + Sync + 'static,
{
    let incoming = core.remote.incoming.lock().expect("incoming lock").take();
    let Some(mut incoming) = incoming else {
        return;
    };
    while let Some((peer, conn)) = incoming.recv().await {
        let core = core.clone();
        tokio::spawn(async move { session(&core, peer, conn).await });
    }
}

/// Why a phone was turned away, and whether it stays paired (`keep`): a version
/// mismatch or a problem here is fixable, so the phone keeps its pairing and retries.
struct Refusal {
    reason: String,
    keep: bool,
}

impl From<&str> for Refusal {
    fn from(reason: &str) -> Self {
        Refusal {
            reason: reason.into(),
            keep: false,
        }
    }
}

fn passing(reason: impl ToString) -> Refusal {
    Refusal {
        reason: reason.to_string(),
        keep: true,
    }
}

/// Checks hello and, for a new phone, its pairing code.
async fn handshake(core: &AppCore, peer: &Key, recv: &mut RecvStream) -> Result<(), Refusal> {
    match read_frame(recv).await {
        Ok(Frame::Hello { version }) if version == PROTOCOL_VERSION => {}
        Ok(Frame::Hello { .. }) => return Err(passing(WRONG_VERSION)),
        _ => return Err(NOT_PAIRED.into()),
    }
    let r = core.running().map_err(passing)?;
    if r.store.is_device(peer).map_err(passing)? {
        return Ok(());
    }
    match read_frame(recv).await {
        Ok(Frame::Pair { secret, name }) if core.remote.redeem(&secret) => {
            let name: String = name.trim().chars().take(MAX_DEVICE_NAME).collect();
            let name = if name.is_empty() {
                "Phone".to_string()
            } else {
                name
            };
            r.store.add_device(peer, &name, now_ms()).map_err(passing)?;
            Ok(())
        }
        Ok(Frame::Pair { .. }) => Err(CODE_EXPIRED.into()),
        _ => Err(NOT_PAIRED.into()),
    }
}

async fn deny(conn: &Connection, send: &mut SendStream, no: Refusal) {
    let denied = Frame::Denied {
        reason: no.reason,
        keep: no.keep,
    };
    let _ = write_reply(send, &denied).await;
    let _ = send.finish();
    let _ = tokio::time::timeout(DENIED_LINGER, conn.closed()).await;
}

async fn session(core: &AppCore, peer: Key, conn: Connection) {
    let Ok(Ok((mut send, mut recv))) =
        tokio::time::timeout(HANDSHAKE_TIMEOUT, conn.accept_bi()).await
    else {
        return;
    };
    match tokio::time::timeout(HANDSHAKE_TIMEOUT, handshake(core, &peer, &mut recv)).await {
        Ok(Ok(())) => {}
        Ok(Err(reason)) => return deny(&conn, &mut send, reason).await,
        Err(_) => return,
    }
    // Subscribe before welcoming, so nothing that happens after Welcome is missed.
    let mut events = core.subscribe();
    let vapid_public = core
        .running()
        .ok()
        .and_then(|r| r.pusher.as_ref().map(|p| p.vapid_public()))
        .unwrap_or_default();
    let welcome = Frame::Welcome { vapid_public };
    if write_reply(&mut send, &welcome).await.is_err() {
        return;
    }
    if let Some(old) = core
        .remote
        .live
        .lock()
        .expect("live lock")
        .insert(peer, conn.clone())
    {
        old.close(0u32.into(), b"replaced");
    }
    // Removed while saying hello: hang up. (Only when surely removed: hanging up
    // with "removed" makes the phone forget its pairing.)
    let removed = core
        .running()
        .is_ok_and(|r| r.store.is_device(&peer).is_ok_and(|d| !d));
    if removed {
        core.remote.cut_off(&peer);
        return;
    }
    core.publish(UiEventView::Devices);

    // Bounded, so a phone that stops reading can't grow this computer's memory.
    let (tx, mut outbox) = mpsc::channel::<Frame>(OUTBOX);
    let writer = async {
        while let Some(frame) = outbox.recv().await {
            if write_reply(&mut send, &frame).await.is_err() {
                break;
            }
        }
    };
    let forward = async {
        // Missed events (lagging here, or a phone too far behind) end the
        // session: the phone reconnects and reloads.
        while let Ok(ev) = events.recv().await {
            // A fast game's notes are only good now. One that's behind goes without.
            if matches!(ev, UiEventView::Play { .. }) && tx.capacity() < OUTBOX / 2 {
                continue;
            }
            let Ok(v) = serde_json::to_value(&ev) else {
                continue;
            };
            if tx.try_send(Frame::Event(v)).is_err() {
                break;
            }
        }
    };
    let requests = async {
        loop {
            match read_frame(&mut recv).await {
                Ok(Frame::Request { id, cmd, args }) => {
                    let (ok, err) = match dispatch(core, &peer, &cmd, args) {
                        Ok(v) => (Some(v), None),
                        Err(e) => (None, Some(e)),
                    };
                    // Waits while the phone is behind, so requests stop being read.
                    if tx.send(Frame::Response { id, ok, err }).await.is_err() {
                        break;
                    }
                }
                Ok(_) => continue,
                Err(_) => break,
            }
        }
    };
    tokio::select! {
        _ = writer => {}
        _ = forward => {}
        _ = requests => {}
        _ = conn.closed() => {}
    }

    {
        let mut live = core.remote.live.lock().expect("live lock");
        if live
            .get(&peer)
            .is_some_and(|c| c.stable_id() == conn.stable_id())
        {
            live.remove(&peer);
        }
    }
    conn.close(0u32.into(), b"bye");
    if !core.remote.is_online(&peer) {
        core.set_viewer(ViewerId::Device(peer), None);
    }
    core.publish(UiEventView::Devices);
}

// ---- Tauri commands ------------------------------------------------------------

#[tauri::command]
pub fn pair_start(core: tauri::State<'_, AppCore>) -> Result<PairOffer, String> {
    pair_start_impl(&core)
}

#[tauri::command]
pub fn pair_cancel(core: tauri::State<'_, AppCore>) {
    pair_cancel_impl(&core)
}

#[tauri::command]
pub fn devices(core: tauri::State<'_, AppCore>) -> Result<Vec<DeviceView>, String> {
    devices_impl(&core)
}

#[tauri::command]
pub fn remove_device(core: tauri::State<'_, AppCore>, key: String) -> Result<(), String> {
    remove_device_impl(&core, &key)
}
