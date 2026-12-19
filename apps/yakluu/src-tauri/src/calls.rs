//! Calls in the desktop app: commands for the page, and what each call
//! event means for the store, the screens, notifications and phones.

use serde::Serialize;
use tauri::ipc::{Channel, InvokeBody, InvokeResponseBody, Request};
use tauri::State;
use yakluu_call::video::VideoKind;
use yakluu_call::{CallError, CallEvent, CallView, Outcome, Phase, Sent};
use yakluu_core::messenger::ConnState;
use yakluu_core::{CallLine, CallLineKind, Key};
use yakluu_net::PathKind;

use crate::commands::key_from_hex;
use crate::core::{display_name, AppCore, UiEventView};

/// One 20 ms frame of 16-bit samples.
const FRAME_BYTES: usize = yakluu_voice::FRAME_SAMPLES * 2;
/// The most frames one `call_audio` may carry.
const MAX_BATCH: usize = 10;
const BAD_AUDIO: &str = "Bad audio frame.";
const BAD_VIDEO: &str = "Bad video frame.";
/// Bytes before a video frame's payload, to and from the page.
const VIDEO_HEAD: usize = 10;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CallViewDto {
    pub phase: Phase,
    pub peer: Option<String>,
    pub started_at: Option<i64>,
    pub muted: bool,
    pub deafened: bool,
    pub peer_muted: bool,
    pub peer_deafened: bool,
    pub peer_talking: bool,
    pub path: PathKind,
    pub screen: bool,
    pub camera: bool,
    pub peer_screen: Option<String>,
    pub peer_camera: Option<String>,
}

pub fn dto(v: &CallView) -> CallViewDto {
    CallViewDto {
        phase: v.phase,
        peer: v.peer.map(hex::encode),
        started_at: v.started_at,
        muted: v.muted,
        deafened: v.deafened,
        peer_muted: v.peer_muted,
        peer_deafened: v.peer_deafened,
        peer_talking: v.peer_talking,
        path: v.path,
        screen: v.screen,
        camera: v.camera,
        peer_screen: v.peer_screen.clone(),
        peer_camera: v.peer_camera.clone(),
    }
}

/// A frame from the page: `[1 kind][1 key][8 ts_us LE][payload]`.
pub fn video_body(b: &[u8]) -> Result<(VideoKind, bool, u64, &[u8]), String> {
    if b.len() <= VIDEO_HEAD {
        return Err(BAD_VIDEO.into());
    }
    let kind = VideoKind::from_u8(b[0]).ok_or(BAD_VIDEO)?;
    let key = match b[1] {
        0 => false,
        1 => true,
        _ => return Err(BAD_VIDEO.into()),
    };
    let ts = u64::from_le_bytes(b[2..VIDEO_HEAD].try_into().expect("8 bytes"));
    Ok((kind, key, ts, &b[VIDEO_HEAD..]))
}

/// A frame for the page, in the layout `video_body` reads.
pub fn video_out(kind: VideoKind, key: bool, ts_us: u64, data: Vec<u8>) -> Vec<u8> {
    let mut out = Vec::with_capacity(VIDEO_HEAD + data.len());
    out.push(kind.to_u8());
    out.push(key as u8);
    out.extend(ts_us.to_le_bytes());
    out.extend(data);
    out
}

/// A codec string as WebCodecs names them ("avc1.64002A", "vp8").
fn codec_ok(c: &str) -> bool {
    !c.is_empty()
        && c.len() <= 64
        && c.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct CallLineView {
    pub id: String,
    pub contact: String,
    pub ts: i64,
    pub kind: CallLineKind,
    pub secs: u32,
}

pub fn line_view(l: &CallLine) -> CallLineView {
    CallLineView {
        id: hex::encode(l.id),
        contact: hex::encode(l.contact),
        ts: l.ts,
        kind: l.kind,
        secs: l.secs,
    }
}

/// The chat line for how a call ended, if it gets one.
pub fn line_for(outcome: Outcome) -> Option<(CallLineKind, u32)> {
    use CallLineKind as K;
    let secs = |s: u64| u32::try_from(s.max(1)).unwrap_or(u32::MAX);
    Some(match outcome {
        Outcome::Completed { secs: s } | Outcome::Lost { secs: s } => (K::Call, secs(s)),
        Outcome::Missed => (K::Missed, 0),
        Outcome::Refused => (K::Refused, 0),
        Outcome::NoAnswer => (K::NoAnswer, 0),
        Outcome::Declined => (K::Declined, 0),
        Outcome::Cancelled => (K::Cancelled, 0),
        Outcome::Busy => return None,
    })
}

/// Tells the page how a call ended.
pub fn ended_event(peer: [u8; 32], outcome: Outcome) -> UiEventView {
    let outcome = match outcome {
        Outcome::Completed { .. } => "completed",
        Outcome::Lost { .. } => "lost",
        Outcome::Missed => "missed",
        Outcome::Refused => "refused",
        Outcome::NoAnswer => "no_answer",
        Outcome::Declined => "declined",
        Outcome::Cancelled => "cancelled",
        Outcome::Busy => "busy",
    };
    UiEventView::CallEnded {
        contact: hex::encode(peer),
        outcome,
    }
}

/// While a call is ringing or on, closing the window minimizes it instead of
/// hiding it, so the page keeps capturing and playing.
pub fn close_minimizes(phase: Phase) -> bool {
    phase != Phase::Idle
}

/// How many frames a `call_audio` body of `len` bytes holds.
pub fn audio_frames(len: usize) -> Result<usize, String> {
    if len == 0 || !len.is_multiple_of(FRAME_BYTES) || len / FRAME_BYTES > MAX_BATCH {
        return Err(BAD_AUDIO.into());
    }
    Ok(len / FRAME_BYTES)
}

/// What the shell should do after a call event (the core part is done).
#[derive(Debug, PartialEq, Eq)]
pub enum Effect {
    /// Ringing here: bring the window up, notify, tell phones.
    Ring { peer: Key },
    /// A call rang here unanswered.
    Missed { peer: Key },
    /// A call was answered: start push-to-talk if it's on.
    Started,
    /// No call any more: stop push-to-talk.
    Stopped,
}

/// Publishes the call to every screen, saves call lines and counts missed
/// calls as unread. `last` is the phase seen before, kept by the caller.
pub fn handle(core: &AppCore, ev: &CallEvent, last: &mut Phase) -> Vec<Effect> {
    let mut fx = Vec::new();
    match ev {
        CallEvent::Changed(v) => {
            core.publish(UiEventView::Call { call: dto(v) });
            if v.phase != *last {
                match (v.phase, v.peer) {
                    (Phase::Incoming, Some(peer)) => fx.push(Effect::Ring { peer }),
                    (Phase::Active, _) if *last != Phase::Reconnecting => fx.push(Effect::Started),
                    (Phase::Idle, _) => fx.push(Effect::Stopped),
                    _ => {}
                }
                *last = v.phase;
            }
        }
        CallEvent::Ended { peer, outcome } => {
            core.publish(ended_event(*peer, *outcome));
            save_line(core, *peer, *outcome);
            if *outcome == Outcome::Missed {
                core.on_arrived(peer);
                fx.push(Effect::Missed { peer: *peer });
            }
        }
        CallEvent::KeyframeWanted { kind } => {
            core.publish(UiEventView::VideoKeyframe { kind: *kind });
        }
    }
    fx
}

/// Keeps the line for how a call with `peer` ended (if it gets one) and shows it.
pub fn save_line(core: &AppCore, peer: Key, outcome: Outcome) {
    let (Some((kind, secs)), Ok(r)) = (line_for(outcome), core.running()) else {
        return;
    };
    let line = CallLine {
        id: rand::random(),
        contact: peer,
        ts: now_ms(),
        kind,
        secs,
    };
    if r.store.add_call_line(&line).is_ok() {
        core.publish(UiEventView::CallLine {
            line: line_view(&line),
        });
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// The contact's name as this computer shows it.
pub fn name_of(core: &AppCore, key: &Key) -> String {
    core.running()
        .ok()
        .and_then(|r| r.store.contact(key).ok().flatten())
        .map(|c| display_name(&c))
        .unwrap_or_else(|| "your contact".into())
}

pub async fn start_impl(core: &AppCore, contact: &str) -> Result<(), String> {
    let r = core.running()?;
    let key = key_from_hex(contact)?;
    let c = r
        .store
        .contact(&key)
        .map_err(|e| e.to_string())?
        .ok_or("That contact no longer exists.")?;
    let name = display_name(&c);
    if r.messenger.state(&key) == ConnState::Offline {
        return Err(format!("{name} is offline"));
    }
    r.calls.call(key).await.map_err(|e| match e {
        CallError::AlreadyInCall => "You're already in a call.".to_string(),
        CallError::Offline => format!("{name} is offline"),
        CallError::NeedsUpdate => format!("{name} needs to update YaKluu"),
        CallError::NoCall => e.to_string(),
    })
}

pub fn accept_impl(core: &AppCore) -> Result<(), String> {
    core.running()?.calls.accept().map_err(|e| e.to_string())
}

pub fn leave_impl(core: &AppCore) {
    if let Ok(r) = core.running() {
        r.calls.leave();
    }
}

pub fn lines_impl(core: &AppCore, contact: &str) -> Result<Vec<CallLineView>, String> {
    let r = core.running()?;
    let key = key_from_hex(contact)?;
    let lines = r.store.call_lines(&key).map_err(|e| e.to_string())?;
    Ok(lines.iter().map(line_view).collect())
}

#[tauri::command]
pub async fn call_start(core: State<'_, AppCore>, contact: String) -> Result<(), String> {
    start_impl(&core, &contact).await
}

#[tauri::command]
pub fn call_accept(core: State<'_, AppCore>) -> Result<(), String> {
    accept_impl(&core)
}

#[tauri::command]
pub fn call_decline(core: State<'_, AppCore>) {
    if let Ok(r) = core.running() {
        r.calls.decline();
    }
}

#[tauri::command]
pub fn call_leave(core: State<'_, AppCore>) {
    leave_impl(&core);
}

#[tauri::command]
pub fn call_mute(core: State<'_, AppCore>, on: bool) {
    if let Ok(r) = core.running() {
        r.calls.set_muted(on);
    }
}

#[tauri::command]
pub fn call_deafen(core: State<'_, AppCore>, on: bool) {
    if let Ok(r) = core.running() {
        r.calls.set_deafened(on);
    }
}

#[tauri::command]
pub fn call_state(core: State<'_, AppCore>) -> Result<CallViewDto, String> {
    Ok(dto(&core.running()?.calls.view()))
}

/// Starts (`codec` set) or stops sending screen or camera video.
#[tauri::command]
pub fn video_set(
    core: State<'_, AppCore>,
    kind: VideoKind,
    codec: Option<String>,
) -> Result<(), String> {
    if codec.as_deref().is_some_and(|c| !codec_ok(c)) {
        return Err(BAD_VIDEO.into());
    }
    core.running()?
        .calls
        .set_video(kind, codec)
        .map_err(|e| e.to_string())
}

/// One encoded frame: raw `[1 kind][1 key][8 ts_us LE][payload]`.
#[tauri::command]
pub async fn video_send(core: State<'_, AppCore>, request: Request<'_>) -> Result<Sent, String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(BAD_VIDEO.into());
    };
    let (kind, key, ts, data) = video_body(bytes)?;
    Ok(core
        .running()?
        .calls
        .push_video(kind, key, ts, data.to_vec()))
}

/// Where the peer's video goes: raw frames in `video_send`'s layout, in order.
#[tauri::command]
pub fn video_listen(
    core: State<'_, AppCore>,
    channel: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    core.running()?
        .calls
        .set_video_out(Box::new(move |kind, key, ts, data| {
            let _ = channel.send(InvokeResponseBody::Raw(video_out(kind, key, ts, data)));
        }));
    Ok(())
}

/// What the mic heard: raw little-endian 16-bit PCM, 1 to 10 whole frames.
#[tauri::command]
pub async fn call_audio(core: State<'_, AppCore>, request: Request<'_>) -> Result<(), String> {
    let InvokeBody::Raw(bytes) = request.body() else {
        return Err(BAD_AUDIO.into());
    };
    audio_frames(bytes.len())?;
    let pcm: Vec<i16> = bytes
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    core.running()?.calls.push_mic(&pcm);
    Ok(())
}

/// Where what we hear goes: raw little-endian 16-bit PCM, one frame per message.
#[tauri::command]
pub fn call_listen(
    core: State<'_, AppCore>,
    channel: Channel<InvokeResponseBody>,
) -> Result<(), String> {
    core.running()?.calls.set_playback(Box::new(move |pcm| {
        let bytes = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let _ = channel.send(InvokeResponseBody::Raw(bytes));
    }));
    Ok(())
}

#[tauri::command]
pub fn call_lines(core: State<'_, AppCore>, contact: String) -> Result<Vec<CallLineView>, String> {
    lines_impl(&core, &contact)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_for_maps_outcomes() {
        use CallLineKind as K;
        assert_eq!(
            line_for(Outcome::Completed { secs: 1380 }),
            Some((K::Call, 1380))
        );
        assert_eq!(line_for(Outcome::Lost { secs: 0 }), Some((K::Call, 1)));
        assert_eq!(line_for(Outcome::Completed { secs: 0 }), Some((K::Call, 1)));
        assert_eq!(line_for(Outcome::Missed), Some((K::Missed, 0)));
        assert_eq!(line_for(Outcome::Refused), Some((K::Refused, 0)));
        assert_eq!(line_for(Outcome::NoAnswer), Some((K::NoAnswer, 0)));
        assert_eq!(line_for(Outcome::Declined), Some((K::Declined, 0)));
        assert_eq!(line_for(Outcome::Cancelled), Some((K::Cancelled, 0)));
        assert_eq!(line_for(Outcome::Busy), None);
    }

    #[test]
    fn call_ended_json_names_the_outcome() {
        let names = [
            (Outcome::Completed { secs: 3 }, "completed"),
            (Outcome::Lost { secs: 3 }, "lost"),
            (Outcome::Missed, "missed"),
            (Outcome::Refused, "refused"),
            (Outcome::NoAnswer, "no_answer"),
            (Outcome::Declined, "declined"),
            (Outcome::Cancelled, "cancelled"),
            (Outcome::Busy, "busy"),
        ];
        for (o, name) in names {
            let ev = ended_event([7; 32], o);
            assert_eq!(
                serde_json::to_value(&ev).unwrap(),
                serde_json::json!({"type": "call_ended", "contact": hex::encode([7u8; 32]), "outcome": name})
            );
        }
    }

    #[test]
    fn close_minimizes_only_during_calls() {
        assert!(!close_minimizes(Phase::Idle));
        for p in [
            Phase::Outgoing,
            Phase::Incoming,
            Phase::Active,
            Phase::Reconnecting,
        ] {
            assert!(close_minimizes(p), "{p:?}");
        }
    }

    #[test]
    fn call_audio_rejects_bad_lengths() {
        assert!(audio_frames(0).is_err());
        assert!(audio_frames(1919).is_err());
        assert_eq!(audio_frames(1920), Ok(1));
        assert_eq!(audio_frames(19200), Ok(10));
        assert!(audio_frames(21120).is_err(), "more than 10 frames");
    }

    #[test]
    fn call_view_json_matches_frontend_types() {
        let v = dto(&yakluu_call::CallView {
            phase: Phase::Active,
            peer: Some([2; 32]),
            started_at: Some(5),
            muted: true,
            deafened: false,
            peer_muted: false,
            peer_deafened: true,
            peer_talking: false,
            path: yakluu_net::PathKind::Relay,
            screen: false,
            camera: false,
            peer_screen: None,
            peer_camera: None,
        });
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["phase"], "active");
        assert_eq!(json["peer"], hex::encode([2u8; 32]));
        assert_eq!(json["path"], "relay");
        let mut keys: Vec<_> = json.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        assert_eq!(
            keys,
            [
                "camera",
                "deafened",
                "muted",
                "path",
                "peer",
                "peer_camera",
                "peer_deafened",
                "peer_muted",
                "peer_screen",
                "peer_talking",
                "phase",
                "screen",
                "started_at"
            ]
        );
    }

    #[test]
    fn call_view_json_has_video_fields() {
        let v = dto(&yakluu_call::CallView {
            phase: Phase::Active,
            peer: Some([2; 32]),
            started_at: Some(5),
            muted: false,
            deafened: false,
            peer_muted: false,
            peer_deafened: false,
            peer_talking: false,
            path: yakluu_net::PathKind::Direct,
            screen: true,
            camera: false,
            peer_screen: None,
            peer_camera: Some("vp8".into()),
        });
        let json = serde_json::to_value(&v).unwrap();
        assert_eq!(json["screen"], true);
        assert_eq!(json["camera"], false);
        assert_eq!(json["peer_screen"], serde_json::Value::Null);
        assert_eq!(json["peer_camera"], "vp8");
    }

    #[test]
    fn video_send_parses_its_header() {
        let mut body = vec![1, 1];
        body.extend(77u64.to_le_bytes());
        body.extend([9, 8, 7]);
        assert_eq!(
            video_body(&body),
            Ok((VideoKind::Camera, true, 77, &[9u8, 8, 7][..]))
        );
        assert!(video_body(&body[..10]).is_err(), "no payload");
        assert!(
            video_body(&[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]).is_err(),
            "bad kind"
        );
        assert!(
            video_body(&[0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 1]).is_err(),
            "bad flag"
        );
        // What the page gets back has the same layout.
        assert_eq!(video_out(VideoKind::Camera, true, 77, vec![9, 8, 7]), body);
        assert_eq!(serde_json::to_value(Sent::Dropped).unwrap(), "dropped");
        assert!(codec_ok("avc1.64002A") && codec_ok("vp09.00.40.08") && codec_ok("vp8"));
        assert!(!codec_ok("") && !codec_ok("vp8<script>") && !codec_ok(&"a".repeat(65)));
    }

    #[test]
    fn keyframe_request_reaches_the_page() {
        let ev = UiEventView::VideoKeyframe {
            kind: VideoKind::Screen,
        };
        assert_eq!(
            serde_json::to_value(&ev).unwrap(),
            serde_json::json!({"type": "video_keyframe", "kind": "screen"})
        );
    }
}
