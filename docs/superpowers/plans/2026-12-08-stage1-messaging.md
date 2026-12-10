# YaKluu Stage 1: Encrypted DMs Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The real YaKluu desktop app for Mac and Windows, with text DMs. It
covers contact pairing, an outbox that delivers when both are online, edits,
deletes, replies, reactions, pins, the 1000-message retention limit, profile
names and pictures, the relay notice, "How it works", the tray, and an animated
UI.

**Architecture:** `crates/yakluu-net` (from stage 0) gains configurable ALPNs
and accepting from any known contact. The new `crates/yakluu-core` owns the
encrypted SQLite store, the event model (apply, retention, pins), the sync
protocol, and a `Messenger` service that keeps one connection per contact and
streams changes to the UI. `apps/yakluu` is a Tauri 2 shell with a Svelte 5 UI.

**Tech Stack:** Rust stable, iroh 1.6, tokio, rusqlite (`bundled-sqlcipher-vendored-openssl`),
serde/serde_json, `image` (decode-only checks), Tauri 2 plus the `tray-icon`
feature, `tauri-plugin-autostart`, and `tauri-plugin-notification`; Svelte 5,
Vite, TypeScript, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-08-private-chat-design.md`
(sections: DMs, files, and embeds (text parts only); Retention and pins;
Identity and adding contacts; Relay notice; "How it works" notice; Hardening;
Additions).

## Global Constraints

- App name **YaKluu**; bundle id `app.yakluu.desktop`; window title "YaKluu".
- macOS 13+ (universal) and Windows 10/11, unsigned builds.
- Peers are pinned: only contacts the user added can connect. Unknown keys are
  closed with reason `not paired`. 0-RTT is never used.
- Retention: per DM, keep the **1000 most recent unpinned messages**. Pinned
  messages are never auto-deleted and have no limit. An unpinned message older
  than the newest 1000 is removed at the next daily trim, not instantly. Only
  real messages count toward the limit; edits and reactions don't, and deleting
  a message frees its slot. **A pin always wins:** a Pin event carries the
  message snapshot so a side that already trimmed it restores it.
- Local DB encrypted (SQLCipher). Its 32-byte key lives in the OS keychain as
  service `app.yakluu.desktop`, account `db-key`. The identity uses account
  `identity`.
- Profile picture: square, re-encoded at 256×256, **≤ 300 KB**, static image.
- Notifications never include message text: "New message from {name}".
- Relay notice copy: banner "Connected through backup relay: slower
  connection, calls limited to 720p. Messages are still end-to-end encrypted."
  and a toast "Direct connection restored".
- Close-to-tray: closing the window hides it, and Quit is in the tray menu.
  Launch at login is on by default.
- Webview: strict CSP (`img-src 'self' data: blob:`), no remote scripts,
  capabilities for app commands only. Message text is rendered as text, never
  HTML.
- Animations are disabled when `prefers-reduced-motion: reduce`.

## Review Focus

1. **Both apps come online at the same moment and dial each other** → exactly
   one working connection; no duplicate or lost messages (Task 4
   `simultaneous_dial_converges`).
2. **A message sent while the partner is offline** shows "waiting", then
   "delivered" after they come online, even if the sender restarted the app in
   between (outbox is persisted) (Task 4 `outbox_survives_restart`).
3. **Huge or hostile input from a peer:** a 50 MB frame, malformed JSON, an
   edit or delete for a message they didn't send, or a reaction emoji 5 KB long
   → rejected; the connection may drop but the app never crashes and other
   messages still flow (Task 3 `apply_rejects_foreign_edit`, Task 4
   `oversized_frame_is_rejected`).
4. **Avatar that isn't an image, or is bigger than 300 KB** → a friendly error
   locally; a peer that sends one has it ignored (Task 5).
5. **Wrong DB key or keychain denied on launch** → the app shows a clear error
   screen and does not overwrite or delete the existing database (Task 2
   `wrong_key_fails_without_destroying`, Task 6 `startup_error_is_reported`).

---

## File Structure

```
crates/yakluu-net/src/node.rs         + NodeOptions{alpns}, connect_alpn, accept_known
crates/yakluu-core/
  src/lib.rs
  src/store.rs        Store: open/migrate, contacts, messages, reactions, outbox, profile
  src/model.rs        Contact, Message, MessageStatus, Profile, Event, EventBody, Snapshot
  src/apply.rs        apply_remote(), local_* constructors, retention trim
  src/avatar.rs       validate_avatar()
  src/wire.rs         Frame enum, read_frame/write_frame (u32 len prefix, 1 MiB cap)
  src/sync.rs         run_sync(conn, store, contact) — outbox push, ack, apply
  src/messenger.rs    Messenger: dial/accept loops, tie-breaker, UiEvent channel
  tests/two_nodes.rs  integration tests
apps/yakluu/
  package.json, vite.config.ts, svelte.config.js, tsconfig.json, index.html
  src/main.ts, src/App.svelte, src/lib/api.ts (invoke/listen wrappers + types)
  src/lib/stores.ts   Svelte stores fed by UiEvents
  src/components/     Sidebar.svelte, Chat.svelte, Message.svelte, Composer.svelte,
                      AddContact.svelte, Settings.svelte, HowItWorks.svelte,
                      RelayBanner.svelte, Toast.svelte, Avatar.svelte
  src/styles/app.css  palette from the mockup, motion tokens
  tests/ui.spec.ts    Playwright against src/lib/mock-backend.ts
  src-tauri/          Cargo.toml, build.rs, tauri.conf.json, capabilities/, src/main.rs, src/commands.rs, src/tray.rs
```

---

### Task 1: Net: configurable ALPNs and accept-from-contacts

**Files:** Modify `crates/yakluu-net/src/node.rs`, `crates/yakluu-net/tests/net_e2e.rs`

**Interfaces:**
- Produces:
  - `pub async fn Node::start_with(secret: [u8;32], mode: NetMode, alpns: Vec<Vec<u8>>) -> Result<Node, NetError>`.
    `Node::start` stays as a wrapper with `vec![CONNTEST_ALPN]`.
  - `pub async fn Node::connect_alpn(&self, peer: [u8;32], hint: Option<EndpointAddr>, alpn: &[u8]) -> Result<Connection, NetError>`.
    `connect` calls it with `CONNTEST_ALPN`.
  - `pub async fn Node::accept_known(&self, is_known: impl Fn(&[u8;32]) -> bool) -> Result<([u8;32], Connection), NetError>`:
    no timeout; closes unknown peers with `not paired`; remembers the connection.
  - `pub fn Node::endpoint_addr_for_tests` is unchanged.
  - `pub const CHAT_ALPN: &[u8] = b"yakluu/chat/1";`

- [ ] **Step 1: Failing tests:** `accept_known_admits_listed_and_rejects_others`
  (a set containing A's key; A is accepted and returns A's key; C gets the close
  reason `not paired`) and `chat_alpn_connects` (two nodes started with
  `CHAT_ALPN` connect via `connect_alpn`).
- [ ] **Step 2: Run** `cargo test -p yakluu-net --test net_e2e`. Expected: compile FAIL.
- [ ] **Step 3: Implement**, with `accept_paired` delegating to `accept_known(|k| *k == peer)`.
- [ ] **Step 4: Run** `cargo test -p yakluu-net`. Expected: all pass, including stage 0 tests.
- [ ] **Step 5: Commit** `feat(net): configurable ALPNs and accept from known contacts`

### Task 2: Core store (encrypted SQLite)

**Files:** Create `crates/yakluu-core/{Cargo.toml,src/lib.rs,src/model.rs,src/store.rs}`; add to workspace.

**Interfaces:**
- Produces in `model.rs` (all `Serialize, Deserialize, Clone, Debug, PartialEq`):
  - `pub type Key = [u8; 32];` `pub type MsgId = [u8; 16];` (big-endian ms timestamp in the first 6 bytes, random in the last 10)
  - `pub struct Contact { pub key: Key, pub nickname: Option<String>, pub name: Option<String>, pub avatar: Option<Vec<u8>>, pub added_at: i64 }`
  - `pub enum MessageStatus { Sending, Waiting, Delivered, Received }` (serde lowercase)
  - `pub struct Message { pub id: MsgId, pub contact: Key, pub from_me: bool, pub ts: i64, pub body: String, pub reply_to: Option<MsgId>, pub edited: bool, pub deleted: bool, pub pinned: bool, pub pin_ts: i64, pub grace_until: Option<i64>, pub status: MessageStatus, pub reactions: Vec<(String, bool /*mine*/)> }`
  - `pub struct Profile { pub name: String, pub avatar: Option<Vec<u8>> }`
- Produces in `store.rs`:
  - `pub struct Store` (`Send`, with an inner `Mutex<rusqlite::Connection>`)
  - `pub fn Store::open(path: &Path, key: &[u8;32]) -> Result<Store, StoreError>`.
    It sets `PRAGMA key` from raw hex (`x'..'`), then runs `SELECT count(*) FROM sqlite_master`
    to verify the key. A wrong key → `StoreError::WrongKey`, and the file is
    left untouched. It migrates the schema (version 1).
  - `pub fn Store::open_in_memory(key)`, for tests.
  - Contacts: `add_contact(&Contact)`, `contacts() -> Vec<Contact>`, `contact(&Key) -> Option<Contact>`, `set_contact_profile(&Key, name, avatar)`, `remove_contact(&Key)`.
  - Messages: `upsert_message(&Message)`, `message(&MsgId) -> Option<Message>`, `messages(&Key, limit: usize, before: Option<(i64, MsgId)>) -> Vec<Message>` (newest last), `count_unpinned(&Key) -> usize`.
  - Outbox: `enqueue(&Key, &Event)`, `pending(&Key) -> Vec<Event>`, `ack(&Key, event_id: &[u8;16])`.
  - Profile: `my_profile() -> Profile`, `set_my_profile(&Profile)`.
  - `pub enum StoreError { WrongKey, Io(String) }`, with Display for WrongKey: "Your message database couldn't be unlocked."

- [ ] **Step 1: Failing tests** in `store.rs`: `roundtrip_contact_and_message`;
  `messages_page_newest_last`; `outbox_ack_removes`;
  `wrong_key_fails_without_destroying` (create a file with key K1 and add a
  contact; open with K2 → `Err(WrongKey)`; open with K1 again → the contact is
  still there); `file_is_not_plaintext` (the raw bytes of the file don't
  contain the body "hello-secret").
- [ ] **Step 2: Run** `cargo test -p yakluu-core store`. Expected: compile FAIL.
- [ ] **Step 3: Implement** the schema: tables `contacts`, `messages`
  (`(contact, ts, id)` index), `reactions(msg, emoji, by_me)`, `outbox(contact, event_id, json, seq)`, `profile`.
- [ ] **Step 4: Run.** Expected: 5 passed.
- [ ] **Step 5: Commit** `feat(core): encrypted store`

### Task 3: Events, apply, and retention

**Files:** Create `crates/yakluu-core/src/apply.rs`; extend `model.rs`.

**Interfaces:**
- Produces in `model.rs`:
  - `pub struct Event { pub id: [u8;16], pub ts: i64, pub body: EventBody }`
  - `pub enum EventBody { Msg { id: MsgId, body: String, reply_to: Option<MsgId> }, Edit { id: MsgId, body: String }, Delete { id: MsgId }, React { id: MsgId, emoji: String, on: bool }, Pin { id: MsgId, pinned: bool, snapshot: Option<Snapshot> }, Profile { name: String, avatar: Option<Vec<u8>> } }`
  - `pub struct Snapshot { pub from_sender: bool /* true = author is the event sender */, pub ts: i64, pub body: String, pub reply_to: Option<MsgId> }`
- Produces in `apply.rs`:
  - Limits: `MAX_BODY = 4000` chars; `MAX_EMOJI = 32` bytes; `RETAIN = 1000`; `GRACE = 24 * 3600 * 1000` ms.
  - `pub fn local_send(store, contact, body, reply_to) -> Result<Message, ApplyError>`:
    stores the message (`Waiting`) and enqueues `Msg`.
  - `pub fn local_edit / local_delete / local_react / local_pin(...) -> Result<(), ApplyError>`.
    Edit and delete are only allowed on own messages. `local_pin(true)`
    enqueues `Pin` with a snapshot; `local_pin(false)` sets `grace_until = now + GRACE`.
  - `pub fn set_my_profile_and_broadcast(store, profile)`: enqueues `Profile` to every contact.
  - `pub fn apply_remote(store, contact: &Key, ev: &Event) -> Result<Applied, ApplyError>`,
    where `pub enum Applied { Changed(Vec<MsgId>), ProfileChanged, Ignored }`. It is
    idempotent: re-applying gives `Ignored`. Rules:
    - Edit/Delete only for messages with `from_me == false` (authored by that contact).
    - Pin is last-writer-wins by event ts. For an unknown id with a snapshot, it re-inserts the message.
    - React from the peer sets `(emoji, by_me=false)`.
    - Body > MAX_BODY or emoji > MAX_EMOJI → `Err(ApplyError::Invalid)`.
  - `pub fn trim(store, contact, now: i64, daily: bool) -> Vec<MsgId>`: deletes
    unpinned messages beyond the newest `RETAIN` (ordered by `(ts, id)`).
    Messages with `grace_until > now` are skipped unless `daily` is true **and**
    the grace has expired. It's called after every insert (`daily=false`) and
    by the messenger every 24 h (`daily=true`).
  - `pub fn ack_to_status(store, contact, event_id)`: marks the `Msg` as `Delivered`.

- [ ] **Step 1: Failing tests:** `remote_msg_inserted_once` (apply twice → second
  gives `Ignored`); `apply_rejects_foreign_edit` (a peer edits my message →
  `Ignored`, body unchanged); `body_too_long_rejected`;
  `huge_emoji_rejected`; `trim_keeps_1000_unpinned_plus_pins` (insert 1003
  with 2 pinned among the oldest → 1000 unpinned + 2 pinned remain);
  `delete_frees_slot`; `unpinned_old_message_survives_until_daily_trim`
  (unpin the oldest → `trim(daily=false)` keeps it; after the grace expires,
  `trim(daily=true)` removes it); `pin_restores_trimmed_message_from_snapshot`;
  `pin_last_writer_wins`; `profile_event_updates_contact`.
- [ ] **Step 2: Run** `cargo test -p yakluu-core apply`. Expected: compile FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: all pass.
- [ ] **Step 5: Commit** `feat(core): events, apply rules, retention and pins`

### Task 4: Wire, sync, and Messenger

**Files:** Create `wire.rs`, `sync.rs`, `messenger.rs`, `tests/two_nodes.rs`.

**Interfaces:**
- `wire.rs`: `pub enum Frame { Hello { version: u32 }, Event(Event), Ack { id: [u8;16] }, Done }`
  (serde_json); `pub const MAX_FRAME: usize = 1 << 20;`
  `pub async fn write_frame(&mut SendStream, &Frame)` and
  `pub async fn read_frame(&mut RecvStream) -> Result<Frame, WireError>`.
  A length over MAX_FRAME → `WireError::TooLarge` without reading the body.
- `sync.rs`: `pub async fn run_sync(conn: Connection, store: Arc<Store>, contact: Key, ui: UiTx) -> Result<(), SyncError>`.
  The dialer opens one bi stream and the acceptor accepts it. Each side sends
  `Hello`, then all `pending` events in seq order, and keeps the stream open.
  New outbox events are pushed live through a per-contact `tokio::sync::Notify`.
  Each received Event → `apply_remote`, then `Ack`. A received Ack → `store.ack`
  plus `ack_to_status`. Invalid events are acked and ignored, so a bad event
  never blocks the queue.
- `messenger.rs`:
  - `pub enum UiEvent { Message(Message), MessageRemoved { contact: Key, id: MsgId }, Contact(Contact), Connection { contact: Key, state: ConnState } }`,
    where `pub enum ConnState { Offline, Connecting, Direct, Relay }`.
  - `pub struct Messenger` with
    `pub async fn start(node: Node, store: Arc<Store>) -> (Messenger, tokio::sync::mpsc::UnboundedReceiver<UiEvent>)`,
    `pub fn notify_outbox(&self, contact: &Key)`, `pub fn add_contact_runtime(&self, key: Key)`,
    `pub fn set_addr_hint_for_tests(&self, key: Key, addr: EndpointAddr)`.
  - **Tie-breaker:** for each contact, the side with the bytewise-lower key dials
    (retry with 2 s → 60 s backoff while offline). The higher side only accepts.
    If an accept arrives while a connection to that contact already exists, the
    newer one replaces the older one.
  - A path poll every 2 s emits `Connection` changes (Direct/Relay from
    `path_of`). A daily timer runs `trim(daily=true)` for all contacts.

- [ ] **Step 1: Failing integration tests** (`tests/two_nodes.rs`, LocalOnlyForTests,
  in-memory stores, addr hints): `message_delivered_and_status_updates` (A
  sends → B gets a `UiEvent::Message`; A sees `Delivered`);
  `outbox_survives_restart` (B offline; A sends 3; drop A's Messenger, restart
  on the same file-backed store; start B → B gets 3 in order);
  `simultaneous_dial_converges` (both start at once; 20 messages each way →
  each side has exactly 40); `edit_delete_react_pin_sync`;
  `profile_and_avatar_sync`; `oversized_frame_is_rejected` (raw connection
  writes a 50 MiB length prefix → the receiver drops that connection, the
  Messenger keeps running, and a new message still delivers);
  `unknown_peer_rejected`.
- [ ] **Step 2: Run** `cargo test -p yakluu-core --test two_nodes`. Expected: compile FAIL.
- [ ] **Step 3: Implement** wire, then sync, then messenger.
- [ ] **Step 4: Run.** Expected: all pass, 3 runs in a row with no flakes (`for i in 1 2 3; do cargo test -p yakluu-core --test two_nodes || break; done`).
- [ ] **Step 5: Commit** `feat(core): sync protocol and messenger`

### Task 5: Avatars

**Files:** Create `crates/yakluu-core/src/avatar.rs`; use it in `apply.rs` (Profile) and in `set_my_profile_and_broadcast`.

**Interfaces:** `pub const MAX_AVATAR: usize = 300 * 1024;`
`pub fn validate_avatar(bytes: &[u8]) -> Result<(), AvatarError>`: the size must
be ≤ MAX_AVATAR, the format must be PNG/JPEG/WebP (sniffed via `image::guess_format`),
it must decode its header to exactly 256×256, and it must not be animated (GIF
isn't accepted). `AvatarError` Display: "Profile pictures must be an image
under 300 KB."

- [ ] **Step 1: Failing tests:** `accepts_256_png` (generate with `image`),
  `rejects_text_file`, `rejects_oversized`, `rejects_wrong_dimensions`,
  `remote_profile_with_bad_avatar_keeps_name_drops_avatar`.
- [ ] **Step 2: Run.** Expected: FAIL. **Step 3: Implement.** **Step 4: Run.** Expected: pass.
- [ ] **Step 5: Commit** `feat(core): avatar validation`

### Task 6: Tauri shell

**Files:** `apps/yakluu/src-tauri/*`; add to workspace.

**Interfaces (commands, all `Result<_, String>`, with logic in `*_impl` fns taking `&AppCore` for tests):**
- `get_state() -> InitialState { me: { code, name, avatar_b64 }, contacts: Vec<ContactView>, first_run: bool, warning: Option<String>, startup_error: Option<String> }`
- `add_contact(code: String, nickname: Option<String>) -> { safety_number: String }`.
  Errors: own code → "That's your own code. Paste your partner's code.";
  duplicate → "You've already added this contact."; parse errors use ContactError Display.
- `messages(contact: String /*hex*/, before: Option<String>) -> Vec<MessageView>` (pages of 50)
- `send(contact, body, reply_to: Option<String>) -> MessageView`. An empty or
  whitespace-only body → "Message is empty."
- `edit(id, body)`, `delete(id)`, `react(id, emoji, on)`, `pin(id, pinned)`
- `set_profile(name: String, avatar_b64: Option<String>)`. The name is 1–32
  chars after trimming.
- `dismiss_first_run()`
- The event `ui-event` carries a serialized `UiEvent` (keys and ids as hex,
  avatars as base64).
- `AppCore::start(data_dir, keystore: &dyn KeyStore, mode) -> AppCore`. A
  keychain or DB failure gives `startup_error` set (the UI shows an error
  screen), never a panic, and never deletes the DB.
- `tray.rs`: a tray icon with Open and Quit. Window close → `hide()` + `prevent_close`.
  Autostart is enabled on first run (`tauri-plugin-autostart`, MacosLauncher::LaunchAgent).
  A notification "New message from {name}" fires only when the window isn't focused.

- [ ] **Step 1: Failing tests** (`commands.rs`): `add_own_code_rejected`,
  `add_duplicate_rejected`, `send_empty_rejected`, `name_length_enforced`,
  `startup_error_is_reported` (`FailingStore` for the db-key → `startup_error`
  is Some and the existing db file is unchanged), `send_then_messages_lists_it`.
- [ ] **Step 2: Run.** Expected: FAIL. **Step 3: Implement** (conf: CSP from
  Global Constraints, capabilities for app commands plus autostart/notification
  permissions, `tray-icon` feature). **Step 4: Run.** Expected: pass.
- [ ] **Step 5: Commit** `feat(app): Tauri shell, tray, autostart, notifications`

### Task 7: Svelte UI with animations

**Files:** `apps/yakluu/{package.json,…,src/**}`, `apps/yakluu/tests/ui.spec.ts`, `src/lib/mock-backend.ts`.

Layout and look follow `docs/ui/mockup.html` (screens 1, 2, 5, 6), plus a
Settings panel (name and avatar with a square crop preview). The avatar is
cropped in the browser: center-crop to square → canvas 256×256 →
`toBlob('image/webp', 0.85)`, falling back to PNG, and retried at a lower
quality until ≤ 300 KB.

Motion (all off under reduced motion):
- Messages: `fly({ y: 12, duration: 180 })` + fade on arrival.
- Reactions: scale pop (`scale` 0.6→1, 160 ms).
- Modals: `scale` 0.96 + fade 160 ms. Relay banner: `slide` 200 ms.
- Badges: cross-fade. Sidebar items: background transition 120 ms. Toast: fly from the bottom-right.

UI rules: message text is rendered with `{text}` only (never `{@html}`); status ticks show
sending → ⏳ waiting → ✓✓ delivered; a counter shows "N / 1000 messages kept · pinned don't count";
the first launch shows HowItWorks; a startup_error shows a full-screen error with the message.

- [ ] **Step 1: Failing Playwright tests** against `vite preview` with the mock
  backend injected via `window.__TAURI_INTERNALS__`: `first_run_shows_how_it_works`;
  `add_contact_shows_safety_number`; `send_message_appears_with_waiting_then_delivered`;
  `html_in_message_is_shown_as_text` (body `<img src=x onerror=alert(1)>` → visible
  text, no img element); `relay_banner_appears_and_toast_on_restore`;
  `reduced_motion_disables_animation` (emulate reduced motion → the computed
  `transition-duration` is 0s on a message); `avatar_upload_resizes_to_256`
  (upload a 1000×600 PNG → the mock receives base64 that decodes to 256×256);
  `startup_error_screen`. Each test saves a screenshot to `apps/yakluu/test-results/`.
- [ ] **Step 2: Run** `npx playwright test`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `npm run build && npx playwright test`. Expected: all pass; read the screenshots and fix anything visually broken.
- [ ] **Step 5: Commit** `feat(ui): Svelte UI with animations`

### Task 8: CI and README

- [ ] Add the `apps/yakluu` frontend build and Playwright (`npx playwright install --with-deps chromium`) to the test job; add a second bundle matrix for `apps/yakluu` with artifacts `yakluu-macos` and `yakluu-windows`. Validate the YAML; run `cargo test --workspace`.
- [ ] Update the README with a "YaKluu app" section: install, add each other, what the badges mean, plus a link to How it works.
- [ ] Commit `ci: build YaKluu app; README`.
