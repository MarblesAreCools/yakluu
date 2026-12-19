# Screen Share and Camera Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** During a call, either person can share a display or a window and turn on their camera; the other sees it in the chat, over the same encrypted iroh call connection.

**Architecture:** The page captures (`getDisplayMedia` / `getUserMedia`) and encodes with WebCodecs. Encoded frames go to Rust through a raw-body command. `yakluu-call` sends each frame on its own QUIC uni stream, with a small send window and in-order delivery on the far side. Rust hands frames to the other page over a Tauri `Channel`, which decodes them with `VideoDecoder` and draws them on a canvas.

**Tech Stack:** Rust (iroh 1.6 uni streams, tokio), Tauri 2 (raw IPC, `Channel`), Svelte 5, WebCodecs, Playwright (Chromium fake capture).

**Spec:** `docs/superpowers/specs/2026-12-19-streaming-design.md`

## Global Constraints

- Kinds: `screen` and `camera`. One of each per person.
- Wire: uni stream per frame. Header: `[1 version][8 call LE][1 kind: 0 screen, 1 camera][1 flags: bit0 key][4 seq LE][8 ts_us LE]` (23 bytes), then the payload. Payload at most **4 MiB**.
- Send window: at most **3** frames in flight per kind. A delta frame over the window is dropped (`Sent::Dropped`). A keyframe is always sent and resets older in-flight streams of its kind.
- Receive: in order. A gap not healed within **100 ms**, or a keyframe arriving, skips ahead. Delta frames after a skip are dropped until a keyframe. Keyframe requests at most every **500 ms**.
- Sender keyframe every **2 s**, and on request.
- Presets: screen **1080p60 6 Mbps** (default) or **720p30 2.5 Mbps**; camera **720p30 1.5 Mbps**; on the relay, screen at most 720p30 and camera at most 480p30. Bitrate floor **300 kbps**. On a drop, bitrate × 0.7 (at most once a second); after 4 s without drops, × 1.15 up to the preset.
- Codec preference: `avc1.64002A`, `avc1.4D002A`, `avc1.42002A` (Annex B), then `vp09.00.40.08`, then `vp8`.
- Copy (exact): "Share screen", "Stop sharing", "Camera", "Camera off", "You're sharing your screen", "Full screen", "This video can't be played here.", "Screen share quality", the Mac screen-recording text in the spec.
- Phones never send or show video.
- Public repo: fixture names "Sofía" and "Pablo" only. Commits end with the session's trailers; no model names.
- Build env: `CARGO_INCREMENTAL=0`. Playwright after `npm run build`, `--trace off`.

## Review Focus

1. **The shared window closes, or the system's "Stop sharing" is pressed.** Sharing stops, the peer's view goes away, nothing keeps encoding. Test: Task 5 `share_stops_when_the_track_ends`.
2. **The link is slow (relay).** Delta frames are dropped and the bitrate falls, voice keeps flowing. Test: Task 1 `window_drops_deltas_not_keys`, Task 4 `bitrate_falls_on_drops`.
3. **A frame goes missing.** The receiver doesn't feed a broken chain to the decoder; it asks for a keyframe. Test: Task 1 `gap_waits_then_skips_to_key`, Task 2 `lost_frame_asks_for_keyframe`.
4. **The call ends while sharing.** Capture stops on both sides and the camera light goes off. Test: Task 5 `call_end_stops_capture`.
5. **A huge or malformed stream from the peer.** Dropped without reading more than 4 MiB, never panics. Test: Task 1 `header_rejects_junk`, Task 2 `oversize_frame_is_refused`.

---

### Task 1: Video wire format and pure send/receive rules

**Files:** Create `crates/yakluu-call/src/video.rs`; modify `src/lib.rs`, `src/proto.rs`.

**Interfaces — Produces:**
- `enum VideoKind { Screen, Camera }` (serde snake_case, `u8` 0/1).
- `struct FrameHeader { call: CallId, kind: VideoKind, key: bool, seq: u32, ts_us: u64 }`, `HEADER_LEN = 23`, `MAX_FRAME = 4 << 20`, `encode_header(&FrameHeader) -> [u8; 23]`, `decode_header(&[u8]) -> Option<FrameHeader>`.
- `struct SendWindow` with `try_send(key: bool) -> Option<Vec<u64>>`: `None` = drop; `Some(ids_to_reset)`. `admit` assigns a stream token, `done(token)`.
- `struct Reorder` with `push(h: FrameHeader, data, now) -> Vec<(FrameHeader, Vec<u8>)>`, `tick(now) -> (Vec<..>, bool /* want keyframe */)`.
- `proto::Control::{Video{call, kind, codec: Option<String>}, Keyframe{call, kind}}`.

- [ ] Tests: `header_round_trip`, `header_rejects_junk`, `window_drops_deltas_not_keys`, `key_resets_older_inflight`, `in_order_delivery`, `gap_waits_then_skips_to_key`, `deltas_after_skip_wait_for_key`, `control_video_round_trip`.
- [ ] Run `cargo test -p yakluu-call --lib video`: FAIL, then implement, then PASS.
- [ ] Commit "call: video wire format, send window and in-order delivery".

### Task 2: Video in the call engine

**Files:** Modify `crates/yakluu-call/src/engine.rs`; test `tests/video.rs`.

**Interfaces — Produces:**
- `CallView` gains `screen: bool, camera: bool, peer_screen: Option<String>, peer_camera: Option<String>` (codec strings).
- `Calls::set_video(kind, codec: Option<String>) -> Result<(), CallError>` (only while Active/Reconnecting; announces with `Control::Video`).
- `Calls::push_video(kind, key, ts_us, data: Vec<u8>) -> Sent` where `enum Sent { Sent, Dropped, Off }`.
- `Calls::set_video_out(Box<dyn Fn(VideoKind, bool, u64, Vec<u8>) + Send + Sync>)`.
- `CallEvent::KeyframeWanted { kind }`.
- Per link: a `video_loop` accepting uni streams (read header, refuse > `MAX_FRAME`, feed `Reorder`); a 50 ms tick for the reorder timeout and keyframe requests.
- Video state resets when the call ends; a Resume re-announces our video.

- [ ] Tests: `screen_frames_reach_the_peer_in_order`, `peer_video_state_follows_announcements`, `lost_frame_asks_for_keyframe` (test hook drops a frame's stream), `oversize_frame_is_refused`, `video_cleared_when_call_ends`, `set_video_needs_a_call`.
- [ ] Commit "call: screen and camera frames over the call link".

### Task 3: Video in the desktop app (Rust)

**Files:** `apps/yakluu/src-tauri/src/calls.rs`, `core.rs`, `lib.rs`, `build.rs`, `capabilities/default.json`, `voice.rs`, `Info.plist`, `Entitlements.plist`.

**Interfaces — Produces:** commands `video_set{kind, codec: Option<String>}`, `video_send` (raw body: `[1 kind][1 key][8 ts_us LE][payload]`, returns `"sent" | "dropped" | "off"`), `video_listen(channel)` (raw `[1 kind][1 key][8 ts_us LE][payload]`). `CallViewDto` gains the four fields. `UiEventView::VideoKeyframe{kind}`. Mac: `NSCameraUsageDescription`, `com.apple.security.device.camera`; `permission(Camera)` → Allow.

- [ ] Tests: `video_send_parses_its_header`, `call_view_json_has_video_fields`, `camera_is_allowed_and_explained`.
- [ ] Commit "app: video commands, camera permission on the Mac".

### Task 4: Page video pipeline

**Files:** Create `src/lib/video/{codec.ts, share.ts, watch.ts}`; modify `api.ts`, `types.ts`, `tests/mock-backend.js`.

**Interfaces — Produces:**
- `pickCodec(w, h, fps, bitrate) -> Promise<string | null>`.
- `startShare(kind, opts: {quality, relay, onEnded, onError}) -> Promise<Share | null>` (`null` = cancelled); `Share = { stream: MediaStream, stop(), setRelay(on), keyframe() }`.
- `startWatch(onFrame?) -> Watch` with `canvas(kind): HTMLCanvasElement`, `stop()`, `unsupported(kind): boolean`.
- `Bitrate` controller: `drop(now)`, `clean(now)` → new bitrate or null.
- Mock: `video_set`, `video_send` (records sizes; `cfg.video_drop` answers "dropped"; loopback mode echoes frames to the listen channel as the peer's), `video_listen`.

- [ ] Tests (Playwright): `share_sends_encoded_frames`, `peer_frames_are_drawn`, `bitrate_falls_on_drops`.
- [ ] Commit "ui: capture, encode, decode and draw video".

### Task 5: Video UI

**Files:** `CallBar.svelte`, new `VideoStage.svelte`, `Chat.svelte`, `calls.svelte.ts`, `Voice.svelte` (quality), `tests/ui.spec.ts`.

- [ ] Tests: `share_screen_and_stop`, `share_cancel_does_nothing`, `share_stops_when_the_track_ends`, `camera_on_off_with_preview`, `peer_screen_shows_and_full_screen`, `call_end_stops_capture`, `relay_caps_quality`, `screen_permission_text_on_mac`, `quality_setting_is_kept`, `unsupported_codec_says_so`, plus `phone_shows_no_video_buttons`.
- [ ] Commit "ui: share screen and camera in calls".

### Task 6: Docs and full suite

- [ ] README "Calls" gains screen share and camera; full Rust + Playwright suites; push; branch CI green.
- [ ] Commit "docs: screen share and camera".

## For the users after release (not code)

1. Share a whole display each way, then a single window each way. Say whether the Mac's picker offered single windows.
2. Turn the camera on each way.
3. Share while on a call for a few minutes; say if voice stuttered.
