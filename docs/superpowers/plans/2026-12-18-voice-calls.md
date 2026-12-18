# Voice Calls (0.3.0) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Two computers can call each other from a chat. The call rings with a popup and a ringtone, then carries Opus audio over the iroh link, with mute, deafen, push-to-talk, a timer, reconnecting, call lines in the chat, and missed-call notifications on computers and phones.

**Architecture:**
- A new crate, `yakluu-call`, holds everything that doesn't need Tauri:
  - the `yakluu/call/1` wire format: control frames on one bidirectional stream, and audio datagrams;
  - an adaptive jitter buffer;
  - a call engine (`Calls`) that runs ringing, accepting, glare, busy, timeout, reconnect and ending, and moves PCM in and out.
- The app wires `Calls` into `AppCore`. It forwards mic PCM from the page through a raw-body command, and sends decoded PCM back to the page over a Tauri `Channel`. It also turns call events into UI events, call lines, notifications, phone pushes and unread counts.
- The page reuses the 0.2.1 `openVoice` audio path and adds the ringtone, ringback, popup, call bar and call lines.

**Tech Stack:** Rust (tokio, iroh 1.6 datagrams, `yakluu-voice` Opus), Tauri 2 (`tauri::ipc::Channel`, raw IPC bodies), Svelte 5, Web Audio, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-16-voice-calls-design.md`. The 0.2.1 user results retired risks 1, 3 and 4. Risk 2 (a hidden or minimized window) is handled by Task 7's rule.

## Global Constraints

- **ALPN** `b"yakluu/call/1"`. An app without it refuses the protocol. The Call flow then says "{name} needs to update YaKluu".
- **Ringing** stops after **30 s**. The caller gets "No answer" and the callee gets a missed call.
- **Reconnecting** lasts at most **15 s**, then the call ends with "Call lost".
- **Glare:** two calls at once merge into one call, and **the call started by the lower key wins**.
- **Busy from the same peer** means a stale call. End the stale call and ring again.
- **Opus** settings come from `yakluu-voice`: 48 kHz mono, 960-sample (20 ms) frames, FEC, DTX. When muted, deafened, or in PTT mode with the key up, **nothing is sent**.
- **Jitter buffer:** target about **60 ms**, clamped to **40–200 ms**, with PLC and FEC.
- **Copy (exact):**
  - "Incoming call from {name}" (OS notification and phone push)
  - "Missed call from {name}"
  - "Calling {name}…"
  - "No answer"
  - "{name} is offline"
  - "{name} is in another call"
  - "{name} needs to update YaKluu"
  - "Reconnecting…"
  - "Call lost"
  - "Incoming call"
- **Notifications** never contain anything beyond the copy above.
- **Call lines** are local, not synced, and don't count toward the 1000-message limit. A missed call raises unread unless that chat is on screen.
- **Esc** and closing the popup do **not** decline; only Decline does. Leaving the chat or closing the window does not end a call. Quitting does.
- **Sounds** are synthesized in the page and are our own. Nothing is copied from another product.
- **Public repo:** no personal details in code, tests or docs (fixture names "Sofía" and "Pablo" only).
- **Commits** end with the session's Co-Authored-By and Claude-Session trailers, and contain no model names.
- **Versions:** 0.3.0 in `tauri.conf.json`, `apps/yakluu/src-tauri/Cargo.toml` and `apps/yakluu/package.json` (checked by `versions_agree`), then `npm install --package-lock-only`.
- **Build env:** always `CARGO_INCREMENTAL=0`. Run Playwright after `npm run build`, with `--trace off`.

## Review Focus

1. **The callee's window is hidden in the tray or minimized when the ring arrives.** The window comes to the front and the ringtone plays. If the page's AudioContext can't start without a click, the popup still shows and the OS notification still appears (it has its own sound). The ring never fails silently. Test: Task 9 `incoming call shows popup even when audio is locked`.
2. **The mic is blocked or unplugged mid-call.** The call bar shows the mic error text (`micErrorText`) and the call stays up, so you can still hear. Test: Task 9 `call bar shows mic problem and keeps the call`.
3. **The app is quit while ringing or in a call.** The other side sees the call end (a missed call, or "Call · N min") within a few seconds, not after the 15 s reconnect window. Test: Task 4 `shutdown_sends_end`.
4. **A datagram is bigger than `max_datagram_size` (a small relay path MTU).** The frame is dropped, not panicked on, and later frames still go through. Test: Task 5 `oversize_datagram_is_dropped`.
5. **A Ring arrives from a contact who is not paired, or one that was removed.** The connection is closed and the UI never rings. Test: Task 4 `stranger_cannot_ring`.

---

### Task 1: Tell "doesn't speak this protocol" apart from "unreachable"

**Files:**
- Modify: `crates/yakluu-net/src/node.rs` (`NetError`, `connect_alpn`)
- Test: same file's tests (or `crates/yakluu-net/tests/`, wherever the node tests live)

**Interfaces:**
- Produces:
  - `NetError::NoProtocol`, with message "The other app doesn't support this yet."
  - `connect_alpn` returns it when the peer's handshake fails because the ALPN isn't offered (TLS `no_application_protocol`).

- [ ] **Step 1: Write the failing test** `connect_to_app_without_alpn_says_no_protocol`. Two `LocalOnlyForTests` nodes: B is started with only `CHAT_ALPN`, and runs an accept loop that never matches (`accept_known(|_| true)` in a spawned task). A calls `connect_alpn(b, Some(b_addr), b"yakluu/call/1")`. Assert `Err(NetError::NoProtocol)`, within 5 s.
- [ ] **Step 2: Run it.** Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu-net no_protocol`. Expected: FAIL (it gets `Unreachable`).
- [ ] **Step 3: Implement.** In `connect_alpn`, keep the handshake error instead of `|_| Unreachable`. Map the error iroh/quinn reports for a refused ALPN to `NoProtocol`; find its shape with the test (a crypto/TLS alert close, code 0x178, or its iroh wrapper). Every other error stays `Unreachable`.
- [ ] **Step 4: Run it.** Run the same command. Expected: PASS. Then run `cargo test -p yakluu-net`. Expected: all pass.
- [ ] **Step 5: Commit** with the message "net: report a missing protocol separately".

### Task 2: `yakluu-call` crate with the wire format

**Files:**
- Create: `crates/yakluu-call/Cargo.toml`, with deps `yakluu-net`, `yakluu-voice`, `iroh = "1.6"`, `tokio` (rt, sync, time, macros), `serde`, `serde_json`, `thiserror`, `rand`, `tracing`. Dev-deps: `tokio` full. `[features] test-hooks = []` (test-only helpers named below).
- Create: `crates/yakluu-call/src/lib.rs`, `src/proto.rs`
- Modify: root `Cargo.toml` (add the member)

**Interfaces:**
- Produces, in `proto.rs`:
  - `pub const CALL_ALPN: &[u8] = b"yakluu/call/1";`
  - `pub type CallId = u64;`
  - `#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)] #[serde(tag = "t", rename_all = "snake_case")] pub enum Control`, with variants:
    - `Ring { call: CallId }`
    - `Resume { call: CallId }`
    - `Accept { call: CallId }`
    - `Decline { call: CallId }`
    - `Busy { call: CallId }`
    - `End { call: CallId }`
    - `State { call: CallId, muted: bool, deafened: bool }`
  - `pub async fn write_control(send: &mut iroh::endpoint::SendStream, c: &Control) -> std::io::Result<()>`. Framing: a u16 big-endian length, then the JSON.
  - `pub async fn read_control(recv: &mut iroh::endpoint::RecvStream) -> std::io::Result<Option<Control>>`. It returns `None` on a clean end, and an error for frames over 1024 bytes or for unknown JSON.
  - `#[derive(Clone, Debug, PartialEq)] pub struct Packet { pub call: CallId, pub seq: u16, pub ts: u32, pub payload: Vec<u8> }`. Here `ts` counts samples sent, including frames DTX skipped.
  - `pub fn encode_packet(p: &Packet) -> Vec<u8>` and `pub fn decode_packet(b: &[u8]) -> Option<Packet>`. Layout:
    - byte 0 = version `1`
    - `call` as u64 little-endian
    - `seq` as u16 little-endian
    - `ts` as u32 little-endian
    - then the payload

    The header is 15 bytes. `decode_packet` returns `None` for a wrong version, a short buffer, or an empty payload.

- [ ] **Step 1: Write failing tests** in `proto.rs`:
  - `packet_round_trips`: seq 65535, ts u32::MAX, a 120-byte payload, round-trips equal.
  - `packet_rejects_junk`: `decode_packet(&[])`, a wrong version byte, and a header with no payload all give `None`.
  - `control_round_trips_over_a_stream`: a tokio duplex isn't an iroh stream, so test the framing helpers through generic `AsyncWrite`/`AsyncRead` (make the two functions generic over `tokio::io::AsyncWrite + Unpin` / `AsyncRead + Unpin`; iroh streams implement both). Write every variant, read them back equal, then read `None` after shutdown.
  - `control_refuses_huge_frame`: a length prefix of 5000 gives `Err`.
- [ ] **Step 2: Run.** Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu-call`. Expected: FAIL (it doesn't compile yet).
- [ ] **Step 3: Implement** `proto.rs` as specified, and re-export it from `lib.rs`.
- [ ] **Step 4: Run.** Run the same command. Expected: PASS.
- [ ] **Step 5: Commit** with the message "call: wire format for yakluu/call/1".

### Task 3: Jitter buffer, FEC decode and talk detection

**Files:**
- Create: `crates/yakluu-call/src/jitter.rs`
- Modify: `crates/yakluu-voice/src/codec.rs` (add FEC decode)

**Interfaces:**
- Produces, in `yakluu-voice`: `VoiceDecoder::decode_fec(&mut self, next: &[u8]) -> Result<Vec<i16>, CodecError>`. It rebuilds the *previous* lost frame from `next`'s in-band FEC (libopus decode with `fec = true`, a 960-sample output).
- Produces, in `jitter.rs`:
  - `pub const FRAME: Duration = Duration::from_millis(20);`
  - `pub const MIN_TARGET: Duration = 40 ms`, `MAX_TARGET = 200 ms`, `START_TARGET = 60 ms`.
  - `pub enum Pull { Frame(Vec<u8>), Fec(Vec<u8>), Conceal, Idle }`. `Fec` carries the *next* packet's payload, for `decode_fec`.
  - `pub struct JitterBuffer`, with:
    - `new() -> Self`
    - `push(&mut self, seq: u16, ts: u32, payload: Vec<u8>, arrival: Instant)`
    - `pop(&mut self, now: Instant) -> Pull`, called once every 20 ms
    - `target(&self) -> Duration`
  - `pub struct TalkDetector`, with `new()` and `feed(&mut self, pcm: &[i16], now: Instant) -> Option<bool>`. It returns `Some` only when the state changes. "Talking" means RMS > 600 (of i16 full scale) in a frame. It stops after 300 ms without such a frame.
- Behaviour that the tests pin:
  - **Before the first frame,** it waits until it holds `target` worth of audio (3 frames at the start). Until then it returns `Idle`.
  - **Packets in order** are played in order. Sequence numbers wrap at u16.
  - **A missing seq whose next packet is already buffered** gives `Fec(next payload)`, and then the next packet as a normal `Frame` on the following pop.
  - **A missing seq with nothing buffered** gives `Conceal`, up to 3 times in a row, and then `Idle` until packets come again.
  - **Consecutive seq with a ts jump** (the sender's DTX) is not loss: no `Conceal`.
  - **A packet older than what was already played** is dropped.
  - **The target** follows an RFC 3550-style interarrival-jitter estimate: target = 20 ms + 2×jitter, clamped to 40–200 ms. When it holds more than target + 60 ms, it drops the oldest frame to catch up.
- [ ] **Step 1: Write failing tests:**
  - `decode_fec_rebuilds_a_lost_frame` (yakluu-voice): encode 10 frames of a 440 Hz tone, then call `decode_fec(packet[5])`. The result is 960 samples with RMS within 50 % of the original frame 4.
  - `in_order_plays_after_prebuffer`
  - `reordered_packets_play_in_order`
  - `single_loss_uses_fec_from_next`
  - `burst_loss_conceals_three_then_idles`
  - `dtx_gap_is_not_loss`
  - `late_packet_is_dropped`
  - `seq_wraps`
  - `target_grows_with_jitter_and_clamps` (feed arrivals with ±80 ms jitter: target ≤ 200 ms and > 60 ms; steady 20 ms arrivals: target ends at 40 ms)
  - `overfull_buffer_catches_up`
  - `talk_detector_hangover` (loud, then silent for 280 ms → still talking; at 320 ms → `Some(false)`)
- [ ] **Step 2: Run.** Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu-voice -p yakluu-call`. Expected: FAIL.
- [ ] **Step 3: Implement** to the behaviour above. The buffer is a `BTreeMap` keyed by unwrapped sequence number (u64, unwrapped against the last played).
- [ ] **Step 4: Run.** Run the same command. Expected: PASS.
- [ ] **Step 5: Commit** with the message "call: jitter buffer, FEC and talk detection".

### Task 4: Call engine signalling

**Files:**
- Create: `crates/yakluu-call/src/engine.rs`
- Test: `crates/yakluu-call/tests/signalling.rs`

**Interfaces:**
- Consumes: `Node::{route, connect_alpn, path}`, `path_of`, `NetError::NoProtocol` (Task 1), and the `proto` items (Task 2).
- Produces:
  - Constants: `pub const RING_TIMEOUT: Duration = 30 s; pub const RECONNECT_WINDOW: Duration = 15 s;`. Under `#[cfg(feature = "test-hooks")]`, `Calls::set_timeouts_for_tests(ring, reconnect)`.
  - `pub type Key = [u8; 32];`
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)] #[serde(rename_all = "snake_case")] pub enum Phase { Idle, Outgoing, Incoming, Active, Reconnecting }`
  - `#[derive(Clone, Debug, PartialEq, Serialize)] pub struct CallView`, with fields:
    - `phase: Phase`
    - `peer: Option<Key>`
    - `started_at: Option<i64>` (Unix ms when it became Active)
    - `muted`, `deafened`, `peer_muted`, `peer_deafened`, `peer_talking`: all `bool`
    - `path: yakluu_net::PathKind`
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq)] pub enum Outcome`, with variants:
    - `Completed { secs: u64 }`
    - `Lost { secs: u64 }`
    - `Missed` (callee, never answered)
    - `Refused` (callee pressed Decline)
    - `NoAnswer` (caller, 30 s)
    - `Declined` (caller, the peer declined)
    - `Cancelled` (caller hung up while ringing)
    - `Busy` (caller, the peer is in a call with someone else)
  - `#[derive(Clone, Debug, PartialEq)] pub enum CallEvent { Changed(CallView), Ended { peer: Key, outcome: Outcome } }`
  - `#[derive(Debug, thiserror::Error, PartialEq, Eq)] pub enum CallError`, with variants:
    - `AlreadyInCall`
    - `Offline`
    - `NeedsUpdate`
    - `NoCall`
  - `#[derive(Clone)] pub struct Calls`, with methods:
    - `pub fn start(node: Node, allow: impl Fn(&Key) -> bool + Send + Sync + 'static) -> (Calls, mpsc::UnboundedReceiver<CallEvent>)`. It registers `node.route(CALL_ALPN, allow)`. The node must have been started with `CALL_ALPN`, and an accept loop must be running.
    - `pub async fn call(&self, peer: Key) -> Result<(), CallError>`. It returns once ringing has started, or with `Offline` or `NeedsUpdate`.
    - `pub fn accept(&self) -> Result<(), CallError>`
    - `pub fn decline(&self)`
    - `pub fn leave(&self)`. It cancels an outgoing call, or ends an active or reconnecting one. With no call, it does nothing.
    - `pub fn set_muted(&self, on: bool)`
    - `pub fn set_deafened(&self, on: bool)`. Deafening also mutes. Un-deafening restores the mute state from before.
    - `pub fn view(&self) -> CallView`
    - `pub async fn shutdown(&self)`. It sends `End` if a call is up (at most 1 s), then stops.
- Rules (from the spec, decided here):
  - **One connection per call.** The caller opens it and a bidirectional stream, and sends `Ring{call}` (call = a random u64). The callee replies `Accept`, `Decline` or `Busy` on the same stream. Either side can send `End`, which leaves the other side with `Completed`/`Lost` or `Missed`/`Cancelled` as fits.
  - **Ring timeout.** 30 s without an answer: the caller sends `End`, and gets `Ended NoAnswer`. The callee's ring ends: `Missed`.
  - **Caller cancels.** The callee gets `Missed`.
  - **Glare.** We are `Outgoing` to P and a `Ring` arrives from P.
    - If our key < P's: close the incoming connection (reason "glare") and keep waiting.
    - If our key > P's: drop our outgoing (no `Ended` event) and accept theirs at once. Both end in `Active` with the lower key's call id.
  - **A `Ring` from our current peer while Active or Reconnecting** is a stale call. End ours silently (no `Ended`), and ring as a fresh incoming call.
  - **A `Ring` from anyone else while not Idle:** reply `Busy` and close.
  - **Active.** Each side sends `State` whenever mute or deafen changes, and once right after Accept.
  - **Reconnect.** The connection closes without an `End` while Active → `Reconnecting`.
    - The side with the lower key redials every 1 s with `Resume{call}`.
    - The other side accepts a `Resume` with the same call id → `Active` again, keeping `started_at`.
    - After 15 s it gives up: `Ended Lost{secs}`.
  - **Events.** `Changed` is sent on every change to the `CallView`.
- [ ] **Step 1: Write failing tests.** The `signalling.rs` helper `pair()` starts two `LocalOnlyForTests` nodes with `CALL_ALPN` and accept loops, gives each the other's address hint (add `Calls::set_addr_hint_for_tests(key, EndpointAddr)`), allows each other, and returns `(a, a_rx, b, b_rx)`. Waits use `next_event(rx, pred)` with a 5 s timeout.
  - `ring_accept_end`: a.call(b) → b gets `Changed(phase Incoming, peer a)` → b.accept() → both reach `Active` with the same `started_at` within 1 s → a.leave() → a gets `Ended Completed`, b gets `Ended Completed`, and both views are `Idle`.
  - `decline`: a gets `Ended Declined`, b gets `Ended Refused`.
  - `caller_cancel_is_missed`: a.leave() while ringing → a gets `Cancelled`, b gets `Missed`.
  - `ring_timeout` (test hooks: ring 1 s): a gets `NoAnswer`, b gets `Missed`.
  - `glare_merges`: a and b call each other at the same moment (`tokio::join!`). Both reach `Active` with a single call, and neither gets an `Ended` event.
  - `busy_with_someone_else`: three nodes; a and b are in a call, then c calls a → c gets `Ended Busy`, and a stays Active with b.
  - `stale_call_rings_again`: a and b are Active. b's engine is dropped without `End` and a new b engine is started on the same node key, then calls a → a gets `Incoming` from b, with no `Ended` event for the stale call.
  - `reconnect_within_window` (hooks: reconnect 3 s): close the call connection from one side without `End` (`cut_for_tests()`) → both go to `Reconnecting` → both return to `Active` with an unchanged `started_at`.
  - `reconnect_gives_up`: cut, then stop b's node → a gets `Ended Lost` after the window.
  - `mute_and_deafen_reach_peer`: a mutes → b sees `peer_muted`. a deafens → b sees `peer_deafened`, and a's view is muted. a un-deafens → a is muted again (it was muted before). Repeat starting from unmuted: it ends unmuted.
  - `old_app_needs_update`: b's node is started without `CALL_ALPN` → `a.call(b)` gives `Err(NeedsUpdate)`.
  - `offline_peer`: `a.call(unknown random key)` gives `Err(Offline)` within the 20 s connect timeout. Use a short test hook if it's slow.
  - `stranger_cannot_ring`: b's `allow` returns false for a → `a.call(b)` gives an error or an `Ended`, and b never emits an event.
  - `shutdown_sends_end`: while Active, `a.shutdown()` → b gets `Ended Completed` within 2 s (not `Lost`).
- [ ] **Step 2: Run.** Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu-call --features test-hooks --test signalling`. Expected: FAIL.
- [ ] **Step 3: Implement** `engine.rs`.
  - Structure: one `Mutex<Inner>` holding phase, peer, call id, flags and the current `Connection`, plus a task per call (dial or accept → a control-reader loop). The incoming route task dispatches by the rules above.
  - Keep the state changes in small functions on `Inner` so the rules read as above.
- [ ] **Step 4: Run.** Run the same command. Expected: PASS. Run it three times; it must not be flaky.
- [ ] **Step 5: Commit** with the message "call: ringing, glare, busy, reconnect and end".

### Task 5: Call engine audio

**Files:**
- Modify: `crates/yakluu-call/src/engine.rs`
- Test: `crates/yakluu-call/tests/audio.rs`

**Interfaces:**
- Consumes: `VoiceEncoder`, `VoiceDecoder::{decode, decode_fec}`, `JitterBuffer`, `TalkDetector`, `encode_packet`/`decode_packet`.
- Produces, on `Calls`:
  - `pub fn push_mic(&self, pcm: &[i16])`. It takes whole 960-sample frames; a trailing partial frame is dropped. While not Active, or while muted, deafened, or `ptt == Some(false)`, it only advances `ts`. Otherwise it encodes. Packets of ≤ 2 bytes (DTX) are not sent but advance `ts`. Others are sent with `send_datagram` if they are ≤ `max_datagram_size()`, and dropped otherwise.
  - `pub fn set_ptt(&self, ptt: Option<bool>)`. `None` means open mic; `Some(down)` means push-to-talk with the key held or not.
  - `pub fn set_playback(&self, out: Box<dyn Fn(Vec<i16>) + Send + Sync>)`. While Active and not deafened, a 20 ms tick pops the jitter buffer and decodes it:
    - `Frame` → `decode(Some)`
    - `Fec` → `decode_fec`
    - `Conceal` → `decode(None)`
    - `Idle` → nothing

    Each decoded frame goes to `out` and is fed to the `TalkDetector`. A change in talking updates `peer_talking` and emits `Changed`.
  - Under `test-hooks`: `pub fn set_faults_for_tests(&self, drop_every: Option<u32>, reorder_pairs: bool)`. It applies on the receive side, before the jitter buffer.
  - Received datagrams with another call id are ignored.
- [ ] **Step 1: Write failing tests.** The helper starts a call with `pair()` (move it to `tests/common/mod.rs`), sends a 440 Hz sine at amplitude 8000 for 1.5 s in real time (one frame each 20 ms with `tokio::time::interval`), and collects b's playback.
  - `tone_arrives`: the collected audio is ≥ 1.2 s, and its zero-crossing frequency over the middle second is 440 ± 10 Hz, with RMS ≥ 40 % of what was sent.
  - `survives_loss_and_reordering`: with `drop_every: Some(7)` and `reorder_pairs: true` the same assertions hold, and no run of more than 3 consecutive near-silent frames (RMS < 200) appears in the middle second.
  - `muted_sends_nothing`: a mutes → b's playback stays `Idle` (no frames for 500 ms while a pushes tone). The same holds for `set_ptt(Some(false))`. With `set_ptt(Some(true))` the tone arrives.
  - `deafened_hears_nothing`: b deafens → b's playback callback gets no frames while a talks.
  - `peer_talking_lights_and_clears`: b's view shows `peer_talking` true while a sends tone, and false within 500 ms after a stops.
  - `oversize_datagram_is_dropped`: a unit test on the send helper. With a `max` smaller than the packet it returns `false` without panicking; the next normal frame is still sent.
- [ ] **Step 2: Run.** Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu-call --features test-hooks --test audio`. Expected: FAIL.
- [ ] **Step 3: Implement** to the interface. A datagram reader task per connection feeds the jitter buffer.
- [ ] **Step 4: Run.** Run the same command (3 times), then `cargo test -p yakluu-call --features test-hooks`. Expected: all PASS.
- [ ] **Step 5: Commit** with the message "call: Opus audio over datagrams".

### Task 6: Call lines in the store

**Files:**
- Modify: `crates/yakluu-core/src/model.rs`, `crates/yakluu-core/src/store.rs`

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)] #[serde(rename_all = "snake_case")] pub enum CallLineKind`, with variants:
    - `Call` (Completed or Lost; `secs` > 0)
    - `Missed`
    - `Refused`
    - `NoAnswer`
    - `Declined`
    - `Cancelled`
  - `#[derive(Clone, Debug, PartialEq, Eq)] pub struct CallLine { pub id: [u8; 16], pub contact: Key, pub ts: i64, pub kind: CallLineKind, pub secs: u32 }`
  - Schema v4:
    ```sql
    CREATE TABLE IF NOT EXISTS call_lines (id BLOB PRIMARY KEY, contact BLOB NOT NULL, ts INTEGER NOT NULL, kind TEXT NOT NULL, secs INTEGER NOT NULL);
    CREATE INDEX IF NOT EXISTS call_lines_by_contact ON call_lines(contact, ts);
    PRAGMA user_version = 4;
    ```
  - `Store::add_call_line(&self, line: &CallLine) -> Result<(), StoreError>`. It keeps only the newest 500 lines per contact.
  - `Store::call_lines(&self, contact: &Key) -> Result<Vec<CallLine>, StoreError>`, oldest first.
  - `remove_contact` also deletes that contact's call lines.
- [ ] **Step 1: Write failing tests:**
  - `call_lines_round_trip_oldest_first`
  - `call_lines_cap_500` (add 505 → 500 remain, and the 5 oldest are gone)
  - `remove_contact_drops_call_lines`
  - `call_lines_not_counted_as_messages` (`messages()` and the 1000-message trim ignore them)
  - `migrates_v3_to_v4` (in the style of `migrates_v2_to_v3`)
- [ ] **Step 2: Run.** Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu-core call_lines migrates`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Run `cargo test -p yakluu-core`. Expected: PASS.
- [ ] **Step 5: Commit** with the message "core: local call lines (schema v4)".

### Task 7: Calls in the desktop app (Rust side)

**Files:**
- Modify:
  - `apps/yakluu/src-tauri/Cargo.toml` (dependency `yakluu-call`; dev-dependency `yakluu-call` with `features = ["test-hooks"]`)
  - `src/core.rs`: add `CALL_ALPN` to the alpns; `Running.calls: Calls`; start `Calls` after `Messenger::start`, with `allow = store has contact`; return the event receiver; `shutdown` calls `calls.shutdown()` first.
  - `src/lib.rs`: a call-event loop; window close during a call minimizes; register the commands.
  - `src/notify.rs`: `incoming_call_body`, `missed_call_body`.
  - `src/push.rs`: `notify_call`.
  - `src/ptt/mod.rs`: a call PTT listener.
  - `src/remote.rs`: allow `call_lines` for phones.
  - `build.rs`, `capabilities/default.json`: the new commands, plus the regenerated `permissions/autogenerated/*` and `gen/schemas`.
- Create: `src/calls.rs` (commands and pure mapping helpers).

**Interfaces:**
- Consumes: `Calls`, `CallEvent`, `Outcome`, `CallView` (Tasks 4–5); `Store::{add_call_line, call_lines}` (Task 6); the existing `unread::on_arrived`, `AppCore::publish`, `tray::show_main`, `voice` settings.
- Produces:
  - **Commands** (JS camelCase arguments):
    - `call_start(contact: String) -> Result<(), String>`. Errors use the exact copy: "{name} is offline", "{name} needs to update YaKluu", "You're already in a call."
    - `call_accept()`, `call_decline()`, `call_leave()`
    - `call_mute(on: bool)`, `call_deafen(on: bool)`
    - `call_state() -> CallViewDto`
    - `call_audio(request: tauri::ipc::Request)`: a raw little-endian i16 body. It must be a multiple of 1920 bytes and ≤ 10 frames, or "Bad audio frame."; it checks the length before copying, then calls `push_mic`.
    - `call_listen(channel: tauri::ipc::Channel<tauri::ipc::InvokeResponseBody>)`. It sets the playback to send `InvokeResponseBody::Raw(LE i16 bytes)` per frame, replacing any older channel.
    - `call_lines(contact: String) -> Vec<CallLineView>`
  - `#[derive(Serialize)] struct CallViewDto`, with fields:
    - `phase` (snake_case)
    - `peer: Option<String>` (hex)
    - `started_at: Option<i64>`
    - `muted`, `deafened`, `peer_muted`, `peer_deafened`, `peer_talking`: `bool`
    - `path: PathKind`
  - `#[derive(Serialize)] struct CallLineView { id: String, contact: String, ts: i64, kind: CallLineKind, secs: u32 }`
  - `UiEventView::Call { call: CallViewDto }` and `UiEventView::CallLine { line: CallLineView }` (types `"call"` and `"call_line"`).
  - Pure: `pub fn line_for(outcome: Outcome) -> Option<(CallLineKind, u32)>`, where:
    - `Busy` → `None`
    - `Completed`/`Lost` → `Call` with secs (min 1)
    - the others map 1:1
  - Pure: `pub fn close_minimizes(phase: Phase) -> bool`, true for Outgoing, Incoming, Active and Reconnecting.
  - `notify.rs`: `pub fn incoming_call_body(name: &str) -> String` → "Incoming call from {name}"; `pub fn missed_call_body(name: &str) -> String` → "Missed call from {name}".
  - `push.rs`: `pub async fn notify_call(&self, store: &Store, contact: &Key, body: &str, total: u32)`. Same as `notify`, but with no QUIET window and the given body. Refactor `payload` into `payload_with(body, contact, total)`.
  - `ptt/mod.rs`: `Ptt` gains a second slot for the call listener. `pub fn call_ptt(app: &AppHandle, on: bool)`:
    - When on, it starts a listener for the saved PTT key whose `on_change` does both: `app.emit("ptt-state")` and `calls.set_ptt(Some(down))`.
    - When off, it drops the listener.
- **Event loop behaviour:**
  - `Changed(v)` → publish `Call`.
  - The first `Incoming` of a ring → `tray::show_main`, the OS notification `incoming_call_body` (even if the window is focused), and `notify_call(incoming_call_body)` to phones.
  - Entering `Active` → if the voice settings say Ptt: `calls.set_ptt(Some(false))` and `call_ptt(true)`; otherwise `set_ptt(None)`.
  - `Ended` → `call_ptt(false)`, then save the line from `line_for`, then publish `CallLine`.
  - For `Missed` additionally:
    - `unread::on_arrived`; publish `Unread` if it counted
    - the OS notification `missed_call_body` (unless that chat is focused)
    - `notify_call(missed_call_body)` to phones
- **Window:** on `CloseRequested`, if `close_minimizes(calls.view().phase)` then `window.minimize()` instead of `hide()`. This is the risk-2 rule: the webview stays live while a call is up.
- [ ] **Step 1: Write failing tests** (app lib unit tests in `calls.rs`, `notify.rs` and `push.rs`):
  - `line_for_maps_outcomes`: all 8 outcomes; Lost 0 s gives secs 1.
  - `close_minimizes_only_during_calls`
  - `call_bodies_say_only_the_name`: exact strings.
  - `notify_call_ignores_quiet_window`: two calls in a row both send, with the fake sender from the existing push tests.
  - `call_audio_rejects_bad_lengths`: test the pure length check `audio_frames(len) -> Result<usize, String>` for 0, 1919, 1920, 19200 and 21120.
  - `cold_start_calls_between_two_cores`: in `commands.rs` tests, in the style of `cold_start_then_restart_keeps_identity_and_messages`. Two `AppCore`s on `LocalOnlyForTests` pair, then A runs `call_start` → B's call-event receiver sees Incoming → B accepts → both Active → A leaves → each store has one `Call` line.
- [ ] **Step 2: Run.** Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu calls notify push cold_start_calls`. Expected: FAIL.
- [ ] **Step 3: Implement** as specified. Register each command in all three places (`generate_handler!`, the `build.rs` COMMANDS list, `capabilities/default.json` as `allow-call-start`, etc.).
- [ ] **Step 4: Run.** Run:
  - `CARGO_INCREMENTAL=0 cargo test --workspace --features yakluu-call/test-hooks`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo fmt --check`
  - the wasm clippy from Global Constraints

  Expected: all pass. Then the cross-target clippy of `ptt/` with the scratch crate (mac and windows). Expected: clean.
- [ ] **Step 5: Commit** with the message "app: calls in the desktop core".

### Task 8: Page audio for calls, and our own tones

**Files:**
- Modify: `apps/yakluu/src/lib/voice/worklet.js` (a bounded FIFO), `src/lib/voice/audio.ts` (`feed`), `src/lib/transport.ts` (channels), `src/lib/api.ts`
- Create: `src/lib/voice/call.ts`, `src/lib/voice/tones.ts`

**Interfaces:**
- Produces:
  - `VoiceIo.feed(pcm: Int16Array): void`. It enqueues without waiting. The `yk-playback` FIFO keeps at most 300 ms; beyond that it drops the oldest samples.
  - `Transport.channel(cb: (data: ArrayBuffer) => void): unknown`. On Tauri it is `new Channel<ArrayBuffer>()` with `onmessage = cb`; the mock registers it.
  - `api.callStart(contact)`, `callAccept()`, `callDecline()`, `callLeave()`, `callMute(on)`, `callDeafen(on)`, `callState()`, `callAudio(bytes: Uint8Array)`, `callListen(cb: (pcm: Int16Array) => void)`, `callLines(contact)`.
  - `call.ts`:
    - `startCallAudio(): Promise<CallAudio>`, where `CallAudio = { micError: string | null; stop(): void }`.
    - It opens `openVoice` with the saved mic and speaker. It batches 2 frames (3840 bytes) into each `callAudio` call, and pipes `callListen` into `io.feed`.
    - If the mic fails or is lost, `micError` is set via `micErrorText`, and playback keeps running.
  - `tones.ts`: `unlockAudio(): void` (resumes a shared AudioContext on the first `pointerdown`/`keydown` anywhere), `ring(): Tone`, `ringback(): Tone`, `Tone = { stop(): void }`.
    - **Ringtone:** two soft sine notes, 660 Hz then 880 Hz, 180 ms each with a 20 ms attack and release, gain 0.25, repeating every 2 s.
    - **Ringback:** one 520 Hz sine pulse, 400 ms long every 3 s, gain 0.12.
    - Each tone sets `document.documentElement.dataset.tone` to `"ring"`, `"ringback"` or `""` on stop, for tests.
    - If the context can't run, it still sets the attribute and returns a no-op `stop`.
- [ ] **Step 1: Write failing tests** in `tests/ui.spec.ts`:
  - `call audio streams mic frames to the core and plays what comes back`: with the fake mic, start a mock call → `__mock.callAudioBytes` gets entries of 3840 bytes. The mock pushes 5 frames into the listen channel → `__mock.fed` (exposed by a test-only hook on `feed`) counts them.
  - `tones set and clear their marker`
- [ ] **Step 2: Run.** Run: `npm run build && npx playwright test --trace off -g "call audio|tones"`. Expected: FAIL.
- [ ] **Step 3: Implement.** Extend `tests/mock-backend.js`:
  - `call_*` handlers and a `cfg.call` state
  - `__mock.callAudioBytes`
  - `__mock.pushCallPcm(n)`
  - `__mock.callEvent(view)` / `__mock.callLine(line)` to emit `call` and `call_line` UI events
  - `__mock.ring(from)` for incoming calls
- [ ] **Step 4: Run.** Run the same command. Expected: PASS.
- [ ] **Step 5: Commit** with the message "ui: call audio path and tones".

### Task 9: Call UI

**Files:**
- Create: `src/lib/calls.svelte.ts` (call state and line text), `src/lib/components/CallBar.svelte`, `src/lib/components/IncomingCall.svelte`
- Modify: `src/lib/types.ts`, `src/lib/app.svelte.ts`, `src/lib/components/Chat.svelte`, `src/lib/components/Sidebar.svelte`, `src/App.svelte`, `tests/ui.spec.ts`, `tests/phone.spec.ts`

**Interfaces:**
- Consumes: Task 7's commands and events, and Task 8's `startCallAudio`, `ring`, `ringback` and `unlockAudio`.
- Produces:
  - Types:
    - `CallView` (mirrors `CallViewDto`)
    - `CallLineKind`
    - `CallLineView`
    - `UiEvent` gains `{ type: "call"; call: CallView }` and `{ type: "call_line"; line: CallLineView }`
  - `calls.svelte.ts`:
    - `call` ($state, from `call` events and `callState()` at start)
    - `lines: Record<string, CallLineView[]>`
    - `loadLines(contact)`
    - `needsUpdate: Record<string, boolean>`
    - `callLineText(line, name, time: string): string`, with this exact copy:
      - missed → `📞 Missed call from ${name} · ${time}`
      - call → `📞 Call · ${max(1, round(secs/60))} min · ${time}`
      - no_answer → `📞 No answer · ${time}`
      - declined → `📞 ${name} declined · ${time}`
      - refused → `📞 Declined call from ${name} · ${time}`
      - cancelled → `📞 Cancelled call · ${time}`
    - A `$effect`-free controller:
      - **Ringing.** On a phase change to `incoming`, start `ring()`; to `outgoing`, start `ringback()`. Stop either on any other phase.
      - **Audio.** On `active`, start `startCallAudio()`, which keeps going across chat switches; on `idle`, stop it.
      - **Ended.** When an `Ended` line comes from the caller's own side, show it for 4 s in the bar ("No answer", "{name} declined", "{name} is in another call", "Call lost").
- UI:
  - **Chat header:** a 📞 button.
    - It is disabled with a `title` reason when: the contact is offline ("{name} is offline"), `needsUpdate` is set ("{name} needs to update YaKluu"), or another call is up ("You're already in a call.").
    - Clicking it calls `callStart`. If the error says "needs to update", set `needsUpdate`.
    - It is hidden on the phone (`isWeb`).
  - **`IncomingCall.svelte`:** a modal popup with the avatar, name, "Incoming call", and **Accept** (green) and **Decline** (red). Esc and clicking outside do nothing. It renders above everything on any screen, including Settings.
  - **`CallBar.svelte`:** at the top of that contact's chat, it shows:
    - the avatar, with a ring while `peer_talking`
    - the name
    - the timer `m:ss` (or `h:mm:ss`) from `started_at`
    - the `Badge` (Direct/RELAY)
    - the peer's small 🔇/🎧 icons
    - **Mute**, **Deafen** and **Leave** buttons
    - "Calling {name}…" with **Cancel** while outgoing
    - "Reconnecting…" while reconnecting
    - the mic error text if `micError`
  - **Sidebar:** the contact row in a call shows a green 📞 marker. Clicking it opens that chat.
  - **Chat list:** call lines are interleaved by `ts` with the messages, as small centered lines. Show lines with ts ≥ the oldest loaded message when `hasOlder[contact]`, otherwise all of them. Phones show the lines too (`call_lines` is allowed in Task 7).
- [ ] **Step 1: Write failing tests** in `ui.spec.ts`:
  - `call button disabled when offline, with reason`
  - `call button shows needs update after refusal`
  - `outgoing call shows calling bar and ringback, cancel stops it`
  - `incoming call popup: accept starts call bar and timer, ringtone stops`
  - `incoming call popup: Esc does not decline, Decline does`
  - `incoming call shows popup even when audio is locked` (the mock makes `AudioContext.resume` reject)
  - `mute, deafen restores previous mute, leave`
  - `peer talking ring and peer mute icons`
  - `reconnecting text then call lost`
  - `call keeps going when switching chats; sidebar shows call marker`
  - `call bar shows mic problem and keeps the call` (the mock mic fails)
  - `call lines render with exact text and order`
  - `missed call raises unread`

  In `phone.spec.ts`:
  - `phone shows call lines, no call button`
- [ ] **Step 2: Run.** Run: `npm run build && npx playwright test --trace off`. Expected: the new tests FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Run the same command. Expected: all pass (the 102 existing plus the new ones).
- [ ] **Step 5: Commit** with the message "ui: call button, popup, call bar and call lines".

### Task 10: Update copy, version 0.3.0 and docs

**Files:**
- Modify: `apps/yakluu/src-tauri/src/update.rs`, `src/lib/updates.svelte.ts`, `src/lib/components/Updates.svelte`, `tests/ui.spec.ts`, `tests/mock-backend.js`, the three version files plus `package-lock.json`, `README.md`

**Interfaces:**
- Produces:
  - `pub const PREPARING: &str = "An update is being prepared. Try again in a few minutes.";`
  - `find` maps `tauri_plugin_updater::Error::ReleaseNotFound` (no `latest.json` yet, a 404) to `Err(PREPARING)`.
  - `upd.step` gains `"preparing"`, set when the error equals `PREPARING`. The UI shows that text in the hint style, not as an error.
- [ ] **Step 1: Write failing tests:**
  - Rust `check_says_preparing_when_latest_json_is_missing`: a plain `TcpListener` HTTP server answers `404`, and the updater config has `dangerousInsecureTransportProtocol: true` with an `http://` endpoint → `find` gives `Err(PREPARING)`.
  - Playwright `update check while release is being prepared` (the mock rejects with `PREPARING`).
- [ ] **Step 2: Run** both. Expected: FAIL.
- [ ] **Step 3: Implement.**
  - Bump to 0.3.0 and run `npm install --package-lock-only`.
  - README: add a "Calls" section saying:
    - how to call
    - that both apps must be open and on 0.3.0
    - that a call keeps going when you close the window: it minimizes instead of hiding
    - that phones only get notified
- [ ] **Step 4: Run the full suite:**
  - `CARGO_INCREMENTAL=0 cargo test --workspace --features yakluu-call/test-hooks`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo fmt --check`
  - the wasm clippy
  - `npm run test:scripts`
  - `npm run build && npx playwright test --trace off`

  Expected: all green, and `versions_agree` passes.
- [ ] **Step 5: Commit** with the message "0.3.0: calls; clearer update copy while a release is building". Push, and check that branch CI passes.

---

## For the users after release (not code)

1. Each of you calls the other once on speakers. Check that the ring, popup, sound both ways and Leave work.
2. **Risk 2:** during a call, close the window (it minimizes) and keep talking for a minute. Say whether audio kept going both ways.
3. A call with PTT while Roblox is focused.
