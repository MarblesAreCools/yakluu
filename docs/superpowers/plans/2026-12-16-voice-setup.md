# Voice setup (0.2.1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship YaKluu 0.2.1 with Settings → Voice (mic test, record-and-play-back through Opus, echo check, mic and speaker pickers, input mode, push-to-talk key with global listening and Mac permission help), so the two users can prove the risky parts on their real computers before calls are built.

**Architecture:** The page captures the mic with `getUserMedia` and plays audio through AudioWorklets in one AudioContext (`src/lib/voice/`). PCM goes to Rust over raw Tauri IPC, where a new pure-Rust-API crate `yakluu-voice` wraps libopus (the calls plan reuses it). Push-to-talk is a small native module in the app (`src-tauri/src/ptt/`): a platform-neutral key table and tracker, plus a listen-only CGEventTap on macOS and low-level hooks on Windows, reporting held/released as a Tauri event.

**Tech Stack:** Rust, `opus` 0.4 (libopus 1.6 built with cmake), `core-graphics` 0.25 (macOS), `windows-sys` 0.61 (Windows), Tauri 2.13, Svelte 5, Web Audio, Playwright with Chromium's fake mic.

**Spec:** `docs/superpowers/specs/2026-12-16-voice-calls-design.md` — this plan covers its "Voice settings" section and risks 1, 3 and 4 of "Risks the builder must retire early". Risk 2 (hidden windows) needs a live call and goes to the calls plan.

## Global Constraints

- Capture constraints exactly: `{ echoCancellation: true, noiseSuppression: true, autoGainControl: true, channelCount: 1 }`; 48 kHz mono; 20 ms frames (960 samples).
- Opus: 48 kHz mono, VOIP application, 32 000 bit/s, in-band FEC on (packet loss 10 %), DTX on.
- Playback goes through an AudioWorklet in the **same AudioContext** as capture.
- Push-to-talk: listen-only global hooks (macOS CGEventTap listen-only; Windows `WH_KEYBOARD_LL`/`WH_MOUSE_LL` that always call `CallNextHookEx`); keys and mouse side buttons; never swallows input.
- Never fail silently: a blocked mic, a missing device, or missing Input Monitoring each says what is wrong and how to turn it back on (off and on again in System Settings on a Mac).
- Speaker picker only where the webview supports `AudioContext.setSinkId`; otherwise the plain line "Uses your computer's default speaker."
- Voice settings are desktop only (not in the phone web app).
- Mac Info.plist `NSMicrophoneUsageDescription`: "YaKluu uses the microphone for voice calls and the mic test."
- Release version **0.2.1** (calls are 0.3.0).
- Public repo: no names or personal details in code, tests or copy (UI copy says "the other person" or uses the contact's name from data).
- Every new Tauri command is registered in `lib.rs` `generate_handler!`, `build.rs` `COMMANDS`, and `capabilities/default.json` as `allow-<dashes>`.

## Review Focus

- **Saved mic or speaker unplugged since last time:** the test still runs on the default device and says "Your chosen microphone isn't connected, so the default one is used." (pinned in Task 4).
- **Mic permission denied or no mic at all:** plain text naming the setting to change and an "Open settings" button, not a dead meter (Task 4).
- **Closing Settings mid-test or mid-recording:** the mic is released (every track ended) and the global key listener stops (Tasks 4 and 5).
- **Recording a PTT key with Escape, Caps Lock, or a left/right click:** Escape cancels, Caps Lock is refused with a reason, plain clicks don't become the key, and the mouse back button doesn't navigate the app (Task 5).
- **Input Monitoring "on" in System Settings but stale after an update:** shown as needing permission, with the off-and-on-again advice and a "Check again" button (Task 5).

---

### Task 1: `yakluu-voice` crate with the Opus codec

**Files:**
- Create: `crates/yakluu-voice/Cargo.toml`, `crates/yakluu-voice/src/lib.rs`, `crates/yakluu-voice/src/codec.rs`
- Modify: `Cargo.toml` (workspace members)

**Interfaces:**
- Produces (in `yakluu_voice::codec`, re-exported at crate root):
  - `pub const SAMPLE_RATE: u32 = 48_000; pub const FRAME_SAMPLES: usize = 960;`
  - `pub struct CodecError(pub String)` — `Display`, `std::error::Error`.
  - `pub struct VoiceEncoder` — `new() -> Result<Self, CodecError>`, `encode(&mut self, frame: &[i16]) -> Result<Vec<u8>, CodecError>` (frame must be exactly `FRAME_SAMPLES`).
  - `pub struct VoiceDecoder` — `new() -> Result<Self, CodecError>`, `decode(&mut self, packet: Option<&[u8]>) -> Result<Vec<i16>, CodecError>` (`None` = lost packet, concealed; always returns `FRAME_SAMPLES` samples).
  - `pub fn loopback(pcm: &[i16]) -> Result<Vec<i16>, CodecError>` — encodes and decodes every frame; `pcm.len()` must be a non-zero multiple of `FRAME_SAMPLES`, at most `MAX_LOOPBACK_SAMPLES = 10 * 48_000`.

- [ ] **Step 1: Write the failing tests** in `codec.rs`:

```rust
fn tone(hz: f32, frames: usize) -> Vec<i16> { /* sine, amplitude 8000 */ }

#[test]
fn tone_survives_encode_and_decode() {
    let pcm = tone(440.0, 50);
    let out = loopback(&pcm).unwrap();
    assert_eq!(out.len(), pcm.len());
    // Opus delays the signal a little: compare at the best lag in 0..=1000 samples,
    // skipping the first 5 frames while the codec settles.
    assert!(best_correlation(&pcm, &out, 1000) > 0.9);
}

#[test]
fn bitrate_is_about_32_kbit() {
    let mut enc = VoiceEncoder::new().unwrap();
    let bytes: usize = tone(440.0, 50).chunks(FRAME_SAMPLES).map(|f| enc.encode(f).unwrap().len()).sum();
    assert!((2_000..=6_000).contains(&bytes), "{bytes} bytes in 1 s"); // 32 kbit/s = 4000 B/s
}

#[test]
fn silence_is_nearly_free() {
    let mut enc = VoiceEncoder::new().unwrap();
    let sizes: Vec<usize> = (0..50).map(|_| enc.encode(&[0; FRAME_SAMPLES]).unwrap().len()).collect();
    assert!(sizes[10..].iter().all(|&n| n <= 3), "{sizes:?}"); // DTX
}

#[test]
fn lost_packet_is_concealed() {
    let mut dec = VoiceDecoder::new().unwrap();
    assert_eq!(dec.decode(None).unwrap().len(), FRAME_SAMPLES);
}

#[test]
fn loopback_rejects_bad_lengths() {
    assert!(loopback(&[]).is_err());
    assert!(loopback(&[0; 961]).is_err());
    assert!(loopback(&vec![0; MAX_LOOPBACK_SAMPLES + FRAME_SAMPLES]).is_err());
    assert!(VoiceEncoder::new().unwrap().encode(&[0; 100]).is_err());
}
```

- [ ] **Step 2: Run to verify they fail**

Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu-voice`
Expected: FAIL to compile (`loopback`, `VoiceEncoder` not defined).

- [ ] **Step 3: Implement** with `opus = "0.4"`: `Encoder::new(48000, Mono, Voip)`, `set_bitrate(Bits(32000))`, `set_inband_fec(true)`, `set_packet_loss_perc(10)`, `set_dtx(true)`; decoder `decode(&[], out, false)` for loss. Crate `edition.workspace`, `license.workspace`; add to workspace members.

- [ ] **Step 4: Run to verify they pass**

Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu-voice && cargo clippy -p yakluu-voice -- -D warnings`
Expected: 5 passed, no warnings.

- [ ] **Step 5: Commit** — `git commit -m "Voice: Opus codec crate"`

---

### Task 2: App backend — voice settings, Opus loopback, mic permission

**Files:**
- Create: `apps/yakluu/src-tauri/src/voice.rs`, `apps/yakluu/src-tauri/Info.plist`
- Modify: `apps/yakluu/src-tauri/Cargo.toml` (`yakluu-voice` path dep), `src/lib.rs` (module, commands, main window built in code), `build.rs`, `capabilities/default.json`, `tauri.conf.json` (window `"create": false`)

**Interfaces:**
- Consumes: `yakluu_voice::{loopback, FRAME_SAMPLES, MAX_LOOPBACK_SAMPLES}`; `store.setting` / `store.set_setting` via `core.running()?.store` (pattern: `awake.rs`).
- Produces:
  - `#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)] pub struct VoiceSettings { pub mode: InputMode, pub ptt_key: Option<String>, pub mic: Option<String>, pub speaker: Option<String> }`, `#[serde(rename_all = "lowercase")] pub enum InputMode { #[default] Open, Ptt }`. Stored as JSON under setting `"voice"`.
  - `pub fn parse_settings(stored: Option<&str>) -> VoiceSettings` (missing or unparsable → default).
  - `pub fn check_settings(s: &VoiceSettings) -> Result<(), String>` — `ptt_key` must satisfy `crate::ptt::keys::lookup(..).is_some()` (Task 3; until then accept any key ≤ 32 chars and leave a `// Task 3` hook — Task 3 tightens it); device ids ≤ 256 chars.
  - Commands: `get_voice_settings() -> VoiceSettings`, `set_voice_settings(settings: VoiceSettings) -> Result<VoiceSettings, String>`, `async voice_loopback(request: tauri::ipc::Request<'_>) -> Result<tauri::ipc::Response, String>` (raw body = little-endian i16 PCM; returns the decoded PCM the same way; `InvokeBody::Json` → error "Send raw audio."), `os_name() -> &'static str` (`std::env::consts::OS`), `open_privacy(kind: String) -> Result<(), String>`.
  - `pub fn privacy_url(os: &str, kind: &str) -> Option<&'static str>`:
    - `("macos","microphone")` → `x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone`
    - `("macos","input_monitoring")` → `x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent`
    - `("windows","microphone")` → `ms-settings:privacy-microphone`
    - anything else → `None` (command returns "Not available on this computer."). Opened with `open <url>` on macOS and `explorer <url>` on Windows via `std::process::Command`.
  - `pub fn permission(kind: tauri::webview::PermissionKind) -> tauri::webview::PermissionResponse` — `Microphone` → `Allow`, everything else → `Default`. The main window is built first thing in `setup` with `WebviewWindowBuilder::from_config(app.handle(), &app.config().app.windows[0])?.on_permission_request(|_, k| voice::permission(k)).build()?`, so WebView2 doesn't show its own prompt (macOS still asks once, using the Info.plist text).

- [ ] **Step 1: Write the failing tests** in `voice.rs`:

```rust
#[test] fn settings_default_and_round_trip() {
    assert_eq!(parse_settings(None), VoiceSettings::default());
    assert_eq!(parse_settings(Some("not json")), VoiceSettings::default());
    let s = VoiceSettings { mode: InputMode::Ptt, ptt_key: Some("KeyV".into()), mic: Some("abc".into()), speaker: None };
    assert_eq!(parse_settings(Some(&serde_json::to_string(&s).unwrap())), s);
    assert_eq!(serde_json::to_value(InputMode::Ptt).unwrap(), "ptt");
}
#[test] fn settings_reject_long_device_ids() {
    let s = VoiceSettings { mic: Some("x".repeat(257)), ..Default::default() };
    assert!(check_settings(&s).is_err());
}
#[test] fn loopback_bytes_round_trip() { /* pcm_from_bytes(bytes_from_pcm(x)) == x; odd byte count → Err */ }
#[test] fn privacy_urls_are_a_fixed_list() {
    assert_eq!(privacy_url("macos", "input_monitoring"), Some("x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent"));
    assert_eq!(privacy_url("windows", "microphone"), Some("ms-settings:privacy-microphone"));
    assert_eq!(privacy_url("windows", "input_monitoring"), None);
    assert_eq!(privacy_url("linux", "microphone"), None);
    assert_eq!(privacy_url("macos", "https://example.com"), None);
}
#[test] fn only_the_microphone_is_allowed() {
    assert!(matches!(permission(PermissionKind::Microphone), PermissionResponse::Allow));
    assert!(matches!(permission(PermissionKind::Camera), PermissionResponse::Default));
}
#[test] fn mac_explains_the_microphone() {
    // Reads Info.plist next to Cargo.toml (CARGO_MANIFEST_DIR) and checks the key and exact text.
}
#[test] fn main_window_is_built_in_code() {
    // tauri.conf.json app.windows[0]: label "main", create == false.
}
```

`pcm_from_bytes(&[u8]) -> Result<Vec<i16>, String>` and `bytes_from_pcm(&[i16]) -> Vec<u8>` are private helpers in `voice.rs`.

- [ ] **Step 2: Run to verify they fail**

Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu --lib voice`
Expected: FAIL to compile.

- [ ] **Step 3: Implement** `voice.rs`, `Info.plist` (a plist dict with only `NSMicrophoneUsageDescription`), the window change, and register the five commands in all three places.

- [ ] **Step 4: Run to verify they pass**

Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu --lib && cargo clippy -p yakluu -- -D warnings`
Expected: all app lib tests pass (the earlier 43 plus the new ones), no warnings.

- [ ] **Step 5: Check the real app still opens** — `cd apps/yakluu && npm run build && cargo build -p yakluu` then run it under `xvfb-run` for 10 s and confirm the log shows no window/setup error (the window now comes from code).

- [ ] **Step 6: Commit** — `git commit -m "Voice: settings, Opus loopback and mic permission in the app"`

---

### Task 3: Push-to-talk listener (native)

**Files:**
- Create: `apps/yakluu/src-tauri/src/ptt/mod.rs` (commands, state), `ptt/keys.rs` (table, tracker — platform-neutral), `ptt/mac.rs`, `ptt/windows.rs`, `ptt/other.rs`
- Modify: `apps/yakluu/src-tauri/Cargo.toml` (`[target.'cfg(target_os = "macos")'.dependencies] core-graphics = "0.25"`, `core-foundation = "0.10"`; `[target.'cfg(windows)'.dependencies] windows-sys = { version = "0.61", features = ["Win32_Foundation", "Win32_UI_WindowsAndMessaging", "Win32_UI_Input_KeyboardAndMouse", "Win32_System_LibraryLoader", "Win32_System_Threading"] }`), `voice.rs` (`check_settings` uses `keys::lookup`), `lib.rs`, `build.rs`, `capabilities/default.json`

**Interfaces:**
- Consumes: `voice::check_settings` from Task 2.
- Produces:
  - `keys::MouseButton { Middle, Back, Forward }`; `keys::Input { Key { mac: u16, win: u16 }, Mouse(MouseButton) }`; `keys::lookup(code: &str) -> Option<Input>` — `code` is the page's `KeyboardEvent.code`, or `"MouseMiddle"`, `"MouseBack"`, `"MouseForward"`. Supported: `KeyA`–`KeyZ`, `Digit0`–`Digit9`, `F1`–`F20`, `ShiftLeft/Right`, `ControlLeft/Right`, `AltLeft/Right`, `MetaLeft/Right`, `Space`, `Tab`, `Enter`, `Backspace`, `Backquote`, `Minus`, `Equal`, `BracketLeft/Right`, `Backslash`, `Semicolon`, `Quote`, `Comma`, `Period`, `Slash`, `ArrowUp/Down/Left/Right`, `Delete`, `Home`, `End`, `PageUp`, `PageDown`, `Numpad0`–`Numpad9`, `NumpadAdd`, `NumpadSubtract`, `NumpadMultiply`, `NumpadDivide`, `NumpadDecimal`, `NumpadEnter`, and the three mouse names. Not `CapsLock`, `Escape`, `F21`+, or anything else. Mac codes are Carbon `kVK_*`, Windows codes are `VK_*` (sided modifiers: `VK_LSHIFT` 0xA0 etc., as low-level hooks report them).
  - `keys::Want { Key(u16), Mouse(MouseButton) }`; `keys::Tracker::new(want: Want)`, `key(&mut self, code: u16, down: bool) -> Option<bool>`, `mouse(&mut self, b: MouseButton, down: bool) -> Option<bool>` — `Some(held)` only when held/released changes (key repeat ignored).
  - `keys::mac_modifier_down(keycode: u16, flags: u64) -> Option<bool>` — for macOS `FlagsChanged`, using the device-dependent bits: LCtrl 59→0x1, LShift 56→0x2, RShift 60→0x4, LCmd 55→0x8, RCmd 54→0x10, LAlt 58→0x20, RAlt 61→0x40, RCtrl 62→0x2000; `None` for non-modifier keycodes.
  - Each platform file: `pub fn listen(want: Want, on_change: Box<dyn Fn(bool) + Send>) -> Result<Listener, ListenError>`; `Listener` stops listening on `Drop`. `pub enum ListenError { NeedsPermission, Unsupported, Failed(String) }`.
    - mac: `CGPreflightListenEventAccess()`; if false, call `CGRequestListenEventAccess()` and return `NeedsPermission` (both `extern "C"` from the CoreGraphics framework). Otherwise a thread runs a listen-only `CGEventTap` (location `Session`, events KeyDown, KeyUp, FlagsChanged, OtherMouseDown, OtherMouseUp; mouse button numbers 2 Middle, 3 Back, 4 Forward) on its own `CFRunLoop`; tap creation failure → `NeedsPermission`; re-enable the tap when it reports `TapDisabledByTimeout`/`TapDisabledByUserInput`; `Drop` stops the run loop and joins. Read only the keycode and flags fields (no keyboard-layout calls, which crash off the main thread).
    - windows: a thread installs `WH_KEYBOARD_LL` and `WH_MOUSE_LL`, keeps the tracker in a `thread_local!`, runs `GetMessageW`; each hook proc **always** returns `CallNextHookEx(..)`; mouse via `WM_MBUTTON*` and `WM_XBUTTON*` (`HIWORD(mouseData)` 1 = Back, 2 = Forward); `Drop` posts `WM_QUIT` with `PostThreadMessageW` and joins.
    - other: always `Unsupported`.
  - `#[derive(Serialize)] #[serde(rename_all = "snake_case")] pub enum PttStatus { Listening, NeedsPermission, Unsupported }`.
  - `#[derive(Default)] pub struct Ptt(Mutex<Option<Listener>>)` managed by the app.
  - Commands: `ptt_start(app: AppHandle, ptt: State<Ptt>, key: String) -> Result<PttStatus, String>` (unknown key → `Err("That key can't be used for push-to-talk.")`; replaces any running listener; each change emits event `"ptt-state"` with `{ "down": bool }`), `ptt_stop(ptt: State<Ptt>)`.

- [ ] **Step 1: Write the failing tests** in `keys.rs`:

```rust
#[test] fn keys_map_to_both_systems() {
    let k = |c| match lookup(c) { Some(Input::Key { mac, win }) => (mac, win), other => panic!("{c}: {other:?}") };
    assert_eq!(k("KeyA"), (0, 0x41));      assert_eq!(k("KeyV"), (9, 0x56));
    assert_eq!(k("Digit1"), (18, 0x31));   assert_eq!(k("F13"), (105, 0x7C));
    assert_eq!(k("ShiftLeft"), (56, 0xA0)); assert_eq!(k("ShiftRight"), (60, 0xA1));
    assert_eq!(k("ControlLeft"), (59, 0xA2)); assert_eq!(k("AltLeft"), (58, 0xA4));
    assert_eq!(k("MetaLeft"), (55, 0x5B)); assert_eq!(k("Backquote"), (50, 0xC0));
    assert_eq!(k("Space"), (49, 0x20));    assert_eq!(k("Numpad0"), (82, 0x60));
    assert_eq!(lookup("MouseBack"), Some(Input::Mouse(MouseButton::Back)));
    for bad in ["CapsLock", "Escape", "F21", "", "Fn", "MouseLeft"] { assert_eq!(lookup(bad), None, "{bad}"); }
}
#[test] fn every_supported_key_has_distinct_codes() {
    // Over the full supported list: no two codes share a mac code, none share a win code.
}
#[test] fn tracker_reports_changes_only() {
    let mut t = Tracker::new(Want::Key(9));
    assert_eq!(t.key(9, true), Some(true));
    assert_eq!(t.key(9, true), None);   // auto-repeat
    assert_eq!(t.key(10, true), None);  // another key
    assert_eq!(t.key(9, false), Some(false));
    assert_eq!(t.key(9, false), None);
    let mut m = Tracker::new(Want::Mouse(MouseButton::Back));
    assert_eq!(m.mouse(MouseButton::Forward, true), None);
    assert_eq!(m.mouse(MouseButton::Back, true), Some(true));
    assert_eq!(m.key(9, true), None);
}
#[test] fn mac_sided_modifiers() {
    assert_eq!(mac_modifier_down(56, 0x2), Some(true));
    assert_eq!(mac_modifier_down(56, 0x4), Some(false)); // only right shift held
    assert_eq!(mac_modifier_down(62, 0x2000), Some(true));
    assert_eq!(mac_modifier_down(9, 0x2), None);
}
```

and in `voice.rs`: `settings_reject_unknown_ptt_keys` — `ptt_key: Some("CapsLock")` → `Err`, `Some("MouseBack")` → `Ok`.

- [ ] **Step 2: Run to verify they fail**

Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu --lib keys`
Expected: FAIL to compile.

- [ ] **Step 3: Implement** `keys.rs`, the three platform files (`#[cfg]`-selected in `mod.rs`), commands, and registration.

- [ ] **Step 4: Run to verify they pass**

Run: `CARGO_INCREMENTAL=0 cargo test -p yakluu --lib && cargo clippy -p yakluu -- -D warnings`
Expected: all pass, no warnings.

- [ ] **Step 5: Commit and prove the platform code compiles** — commit "Voice: push-to-talk listener", push `stage-voice`, and watch the branch CI run.
Expected: `test`, `yakluu-macos` (universal: libopus for both Mac architectures) and `yakluu-windows` bundle jobs succeed. A failure here is fixed before Task 4.

---

### Task 4: Settings → Voice: devices and mic test

**Files:**
- Create: `apps/yakluu/src/lib/voice/worklet.js` (processors `yk-capture`, `yk-playback`), `src/lib/voice/audio.ts`, `src/lib/voice/settings.svelte.ts`, `src/lib/components/Voice.svelte`
- Modify: `src/lib/api.ts`, `src/lib/transport.ts` (invoke args may be a `Uint8Array`), `src/lib/types.ts`, `src/lib/components/Settings.svelte` (`{#if !isWeb}<Voice />{/if}` after `<Updates />`), `tests/mock-backend.js`, `tests/ui.spec.ts`, `playwright.config.ts` (desktop project: `launchOptions.args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream"]`, `permissions: ["microphone"]`)

**Interfaces:**
- Consumes: commands from Task 2.
- Produces:
  - `types.ts`: `export type VoiceSettings = { mode: "open" | "ptt"; ptt_key: string | null; mic: string | null; speaker: string | null }`.
  - `api.ts`: `getVoiceSettings()`, `setVoiceSettings(settings)`, `voiceLoopback(pcm: Int16Array): Promise<Int16Array>` (sends `new Uint8Array(pcm.buffer)`, wraps the returned `ArrayBuffer`), `osName(): Promise<string>`, `openPrivacy(kind: "microphone" | "input_monitoring")`.
  - `settings.svelte.ts`: `export const voice = $state({ loaded: false, settings: <VoiceSettings default>, os: "" })`, `loadVoice(): Promise<void>`, `saveVoice(patch: Partial<VoiceSettings>): Promise<void>`.
  - `audio.ts`:
    - `export const RATE = 48000, FRAME = 960;`
    - `openVoice(opts: { mic: string | null; speaker: string | null }): Promise<VoiceIo>` — `getUserMedia` with the Global Constraints plus `deviceId: { exact: mic }` when set; on `OverconstrainedError`/`NotFoundError` for a chosen device, retries the default and sets `micMissing = true`. Loads `worklet.js` (imported with `?url`) into one `AudioContext({ sampleRate: 48000 })`.
    - `interface VoiceIo { micMissing: boolean; speakerMissing: boolean; onLevel(cb: (level: number) => void): void; onFrame(cb: (f: Int16Array) => void): void; play(pcm: Int16Array): Promise<void>; close(): void }` — `level` is 0..1 from frame RMS as `clamp((20·log10(rms) + 60) / 60, 0, 1)`; `play` resolves when the clip has finished; `close` stops every track and closes the context.
    - `record(io: VoiceIo, ms: number): Promise<Int16Array>` — whole frames only.
    - `beeps(ms: number): Int16Array` — our own echo-check sound: 200 ms tones cycling 660/880/990 Hz with 300 ms gaps, 10 ms fades, peak 0.25.
    - `listDevices(): Promise<{ mics: MediaDeviceInfo[]; speakers: MediaDeviceInfo[] }>`; `export const canPickSpeaker = "setSinkId" in AudioContext.prototype`.
    - `micErrorText(err: unknown, os: string): { text: string; settings: boolean }` with this exact copy:
      - `NotAllowedError`, macos: "YaKluu isn't allowed to use the microphone. In System Settings → Privacy & Security → Microphone, switch YaKluu on. If it's already on, switch it off and on again — macOS can forget after an update." (`settings: true`)
      - `NotAllowedError`, windows: "YaKluu isn't allowed to use the microphone. In Windows Settings → Privacy & security → Microphone, turn on “Microphone access” and “Let desktop apps access your microphone”." (`settings: true`)
      - `NotFoundError`: "No microphone found. Plug one in, then try again."
      - `NotReadableError`: "The microphone is busy or not working. Close other apps using it, then try again."
      - otherwise: "Couldn't start the microphone: " + message.
  - `Voice.svelte` (heading "Voice"):
    - Microphone `<select aria-label="Microphone">` ("Default" + mics) and Speaker `<select aria-label="Speaker">` or the line "Uses your computer's default speaker."; changes save immediately. Device names appear after the mic test has asked for permission.
    - "Start mic test" / "Stop mic test" toggles a `role="meter"` (`aria-label="Mic level"`, `aria-valuenow` 0–100).
    - "Record and play back": records `TEST_MS` (5000, or `window.__VOICE_TEST_MS__`), sends through `voiceLoopback`, plays the result. Status text: "Recording… speak now", "Playing back how you'll sound…", then "Done. That's how the other person will hear you."
    - "Echo check" (with the hint "Use your speakers, not headphones."): plays `beeps(TEST_MS)` through `VoiceIo.play` while recording, then plays the recording. Done text: "Done. If you heard the beeps in the playback, echo cancelling isn't working on this computer — tell the person who builds YaKluu."
    - Notes: `micMissing` → "Your chosen microphone isn't connected, so the default one is used." `speakerMissing` → "Your chosen speaker isn't connected, so the default one is used."
    - Mic errors show `micErrorText` with an "Open settings" button (when `settings` and os is macos/windows) calling `openPrivacy("microphone")`.
    - Closing Settings (component destroy) closes the `VoiceIo`.
  - `mock-backend.js`: `get_voice_settings`/`set_voice_settings` (initial from `cfg.voice`), `voice_loopback` (records byte length in `calls`, returns the same bytes as an `ArrayBuffer`), `os_name` (`cfg.os ?? "macos"`), `open_privacy`.

- [ ] **Step 1: Write the failing UI tests** in `tests/ui.spec.ts` (desktop project; open Settings as the existing Updates tests do; set `__VOICE_TEST_MS__ = 400` in an init script):

```ts
test("voice_mic_test_shows_level", ...)          // click "Start mic test" → meter aria-valuenow > 0 within 5 s (fake mic beeps)
test("voice_record_plays_back_through_opus", ...)  // "Record and play back" → "Done. That's how…"; voice_loopback called once
                                                   //   with byteLength > 0 and byteLength % 1920 === 0
test("voice_echo_check_runs", ...)               // "Echo check" → its Done text; voice_loopback not called
test("voice_picks_and_saves_microphone", ...)    // start test, choose the 2nd option in "Microphone"
                                                   //   → set_voice_settings called with that mic id
test("voice_missing_mic_falls_back", ...)        // cfg.voice.mic = "gone" → start test → meter moves and the micMissing note shows
test("voice_mic_denied_explains", ...)           // init script: getUserMedia rejects DOMException("", "NotAllowedError");
                                                   //   macos text shown; "Open settings" → open_privacy {kind:"microphone"}
test("voice_no_mic_explains", ...)               // NotFoundError → "No microphone found. Plug one in, then try again."
test("voice_speaker_line_without_setSinkId", ...) // init script deletes AudioContext.prototype.setSinkId → the default-speaker line, no Speaker select
test("voice_closing_settings_releases_mic", ...)  // init script records getUserMedia tracks on window; start test, close Settings
                                                   //   → every track readyState === "ended"
test("phone_has_no_voice_section", ...)          // in phone.spec.ts: Settings has no "Voice" heading
```

- [ ] **Step 2: Run to verify they fail**

Run: `cd apps/yakluu && npm run build && npx playwright test --trace off -g voice`
Expected: the new tests FAIL (no "Voice" section); `phone_has_no_voice_section` passes as a guard.

- [ ] **Step 3: Implement** the files above. Capture worklet: accumulate input into 960-sample frames, convert float to Int16 (clamped), `postMessage` each frame (transfer its buffer). Playback worklet: FIFO of Int16 frames, output silence when empty.

- [ ] **Step 4: Run to verify they pass**

Run: `cd apps/yakluu && npm run build && npx playwright test --trace off`
Expected: all desktop and phone tests pass (79 earlier + the new ones).

- [ ] **Step 5: Commit** — `git commit -m "Voice: Settings → Voice with mic test, playback and echo check"`

---

### Task 5: Settings → Voice: input mode and push-to-talk key

**Files:**
- Create: `apps/yakluu/src/lib/voice/keys.ts`
- Modify: `src/lib/components/Voice.svelte`, `src/lib/api.ts`, `tests/mock-backend.js`, `tests/ui.spec.ts`

**Interfaces:**
- Consumes: `ptt_start`/`ptt_stop`, event `ptt-state` (Task 3); `voice`, `saveVoice` (Task 4).
- Produces:
  - `api.ts`: `pttStart(key: string): Promise<"listening" | "needs_permission" | "unsupported">`, `pttStop()`, `onPttState(cb: (down: boolean) => void)` (Tauri `listen("ptt-state")`).
  - `keys.ts`: `keyFromEvent(e: KeyboardEvent | MouseEvent): string | null` (keyboard → `e.code`; mouse buttons 1/3/4 → `"MouseMiddle"`/`"MouseBack"`/`"MouseForward"`; anything else null) and `keyLabel(code: string): string` (`KeyV` → "V", `Digit1` → "1", `ShiftLeft` → "Left Shift", `MetaLeft` → "Left ⌘" on macOS / "Left Windows" on Windows, `MouseBack` → "Mouse back button", `MouseForward` → "Mouse forward button", `MouseMiddle` → "Middle mouse button", `Backquote` → "`", `Numpad0` → "Numpad 0", others → the code).
  - `Voice.svelte` additions:
    - Input mode radio group "Open mic" (default) / "Push-to-talk"; saves immediately.
    - In Push-to-talk mode: "Push-to-talk key: <label or 'None'>" with "Change". Change → "Press a key or mouse button… (Esc to cancel)"; window `keydown`/`mousedown`/`mouseup` listeners in the capture phase while recording, `preventDefault` on keys and on mouse buttons 3/4 (so Back doesn't navigate); Escape cancels without saving; Caps Lock shows "Caps Lock can't be used. Pick another key." and keeps recording; left/right clicks are ignored (recording continues; a "Cancel" button ends it); a valid key saves `ptt_key`.
    - While the section is shown in PTT mode with a key: `pttStart(key)` (again after the key changes); `pttStop()` on switching to Open mic and on destroy.
    - Status: `listening` → "Hold your key to try it — works while other apps are in front." and a light `aria-label="Push-to-talk held"` with `data-on` following `ptt-state`; `needs_permission` (macOS) → "Push-to-talk needs the Input Monitoring permission so YaKluu can see your key while a game is in front. In System Settings → Privacy & Security → Input Monitoring, switch YaKluu on. If it's already on, switch it off and on again — macOS forgets after an update. If it still says this, quit and reopen YaKluu." with buttons "Open Input Monitoring settings" (`openPrivacy("input_monitoring")`) and "Check again" (calls `pttStart` again); `unsupported` → "Push-to-talk isn't available on this computer."
  - `mock-backend.js`: `ptt_start` returns `cfg.ptt ?? "listening"` (switchable with `__mock.setPtt(status)`), `ptt_stop`, `__mock.pttState(down)` emits `"ptt-state"` `{ down }`.

- [ ] **Step 1: Write the failing UI tests**:

```ts
test("voice_ptt_records_a_key", ...)          // choose Push-to-talk, Change, press "v" → "Push-to-talk key: V";
                                               //   set_voice_settings has mode "ptt", ptt_key "KeyV"; ptt_start {key:"KeyV"}
test("voice_ptt_records_mouse_back", ...)     // Change, mouse down/up with button 3 → "Mouse back button"; page URL unchanged
test("voice_ptt_escape_cancels", ...)         // existing key KeyV; Change, Escape → still "V"; no new set_voice_settings
test("voice_ptt_refuses_caps_lock", ...)      // Change, CapsLock → refusal text, still recording; then "v" saves
test("voice_ptt_ignores_plain_clicks", ...)   // Change, left click on the section → still recording
test("voice_ptt_light_follows_key", ...)      // __mock.pttState(true) → light data-on="true"; false → "false"
test("voice_ptt_needs_permission", ...)       // cfg.ptt "needs_permission" → guidance text; "Open Input Monitoring settings"
                                               //   → open_privacy {kind:"input_monitoring"}; __mock.setPtt("listening"), "Check again" → "Hold your key…"
test("voice_ptt_stops_on_close_and_open_mic", ...) // ptt_stop called after switching to Open mic, and again after closing Settings in PTT mode
```

- [ ] **Step 2: Run to verify they fail**

Run: `cd apps/yakluu && npm run build && npx playwright test --trace off -g voice_ptt`
Expected: FAIL (no input mode controls).

- [ ] **Step 3: Implement** `keys.ts` and the `Voice.svelte` additions.

- [ ] **Step 4: Run to verify they pass**

Run: `cd apps/yakluu && npm run build && npx playwright test --trace off`
Expected: all desktop and phone tests pass.

- [ ] **Step 5: Commit** — `git commit -m "Voice: input mode and push-to-talk key in Settings"`

---

### Task 6: Release 0.2.1

**Files:**
- Modify: `apps/yakluu/src-tauri/tauri.conf.json`, `apps/yakluu/src-tauri/Cargo.toml`, `apps/yakluu/package.json`, `apps/yakluu/package-lock.json` (via `npm install --package-lock-only`), `Cargo.lock`, `README.md` (one "Voice setup" paragraph: Settings → Voice, the Mac prompts for Microphone and Input Monitoring, and how to turn them back on after an update)

**Interfaces:**
- Consumes: everything above. Produces: version 0.2.1 (the `versions_agree` test guards the three files).

- [ ] **Step 1: Bump the version** in the three files and refresh both lock files.

- [ ] **Step 2: Run every gate**

Run (repo root): `CARGO_INCREMENTAL=0 cargo fmt --all --check && CARGO_INCREMENTAL=0 cargo clippy --workspace -- -D warnings && CARGO_INCREMENTAL=0 cargo test --workspace && RUSTFLAGS='--cfg getrandom_backend="wasm_js"' cargo clippy -p yakluu-client --target wasm32-unknown-unknown -- -D warnings && cd apps/yakluu && npm run test:scripts && npm run build && npx playwright test --trace off`
Expected: everything passes; `versions_agree` passes with 0.2.1.

- [ ] **Step 3: Commit and push** — `git commit -m "YaKluu 0.2.1"`, push `stage-voice`, confirm the branch CI run is green on all jobs.
