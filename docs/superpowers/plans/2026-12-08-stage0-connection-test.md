# YaKluu Stage 0: Connection Test Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tiny YaKluu Connection Test desktop app for macOS and Windows. Two
people pair by contact code, compare safety numbers, and run a test. The test
reports whether their computers connect **directly** or only **through the
relay**, plus round-trip time and upload/download speed.

**Architecture:** A Cargo workspace. `crates/yakluu-net` holds everything
reusable in stage 1: contact codes, safety numbers, identity storage, the iroh
endpoint with pinned-peer accept, and the test protocol. `apps/conntest` is a
Tauri 2 app with a vanilla TypeScript UI that calls a few Rust commands. No
server: iroh does direct-first connections, n0 DNS plus mainline-DHT discovery,
and falls back to n0 public relays.

**Tech Stack:** Rust stable (edition 2021), iroh 1.x (1.6 at time of writing),
tokio, Tauri 2.x, `keyring` 4.x, `data-encoding`, `sha2`, `crc32fast`,
`serde`, `thiserror`; Vite + TypeScript (no UI framework) for the frontend.
GitHub Actions for macOS and Windows builds.

**Spec:** `docs/superpowers/specs/2026-12-08-private-chat-design.md` (see
"Build stages → 0", "Identity and adding contacts", "Constraints and
consequences", "Hardening against attackers").

## Global Constraints

- App name in all user-facing copy: **YaKluu**. This app's window title is
  "YaKluu Connection Test".
- Platforms: macOS 13+ (universal: Apple Silicon and Intel) and Windows 10/11.
  Builds are unsigned (macOS ad-hoc).
- No server of our own. Connections are direct first, with the relay only as a
  fallback. Discovery uses n0 DNS discovery **and** pkarr over the mainline DHT.
- Peers are pinned: an incoming connection whose remote key isn't the paired
  contact's key is closed right after the handshake, before any protocol runs.
- **0-RTT is never used** for application data.
- Contact codes start with `yakluu:`.
- Safety number: 4 groups of 5 digits, the same on both computers.
- Webview: strict CSP with no remote scripts. Tauri capabilities expose only
  this app's commands (no shell, no fs plugin). Secret keys never cross into
  JavaScript.
- Secret key stored in the OS keychain (macOS Keychain / Windows Credential
  Manager).
- Never leave the user staring at a spinner: every network operation has a
  timeout and a plain-language error.

## Review Focus

1. **Pasting your own code** → "That's your own code. Paste your partner's
   code." (Task 6 test `pairing_with_own_code_is_rejected`.)
2. **A messy pasted code** (extra spaces, newlines, uppercase, missing dashes,
   one wrong character) → spacing and case are accepted; a typo gives "This
   code looks mistyped" via the checksum (Task 1).
3. **Partner offline or unreachable** → the test fails after 20 s with
   "Couldn't reach your partner. Make sure their app is open.", and the app
   stays usable for a retry (Task 3).
4. **Connection drops mid-test** → a clear error, no hang, and retry works
   (Task 4).
5. **Keychain unavailable or access denied** (common for unsigned macOS
   builds) → an error saying the key couldn't be saved, not a crash. The app
   can still run with an in-memory key for this session (Task 5).

---

## File Structure

```
yakluu/
  Cargo.toml                       workspace
  crates/yakluu-net/
    Cargo.toml
    src/lib.rs                     re-exports
    src/contact.rs                 ContactCode encode/parse
    src/safety.rs                  safety_number()
    src/identity.rs                KeyStore trait, KeychainStore, MemoryStore
    src/node.rs                    Node: endpoint setup, pinned accept, connect
    src/conntest.rs                test protocol (server + client), TestReport
    tests/net_e2e.rs               two-node integration tests (local, no relay)
  apps/conntest/
    package.json, vite.config.ts, tsconfig.json, index.html
    src/main.ts, src/style.css     UI
    src-tauri/
      Cargo.toml, build.rc, tauri.conf.json
      capabilities/default.json
      src/main.rs                  Tauri setup
      src/commands.rs              get_my_code, pair, run_test
  .github/workflows/build.yml      macOS + Windows bundles, workspace tests
  README.md                        how the two people run the test
```

---

### Task 1: Workspace and contact codes

**Files:**
- Create: `Cargo.toml`, `crates/yakluu-net/Cargo.toml`, `crates/yakluu-net/src/lib.rs`, `crates/yakluu-net/src/contact.rs`, `.gitignore` (`target/`, `node_modules/`, `dist/`)

**Interfaces:**
- Produces: `pub struct ContactCode { pub key: [u8; 32] }`;
  `impl ContactCode { pub fn encode(&self) -> String; pub fn parse(s: &str) -> Result<ContactCode, ContactError> }`;
  `pub enum ContactError { WrongPrefix, BadLength, Mistyped }` (thiserror, with
  user-facing `Display` text: "This isn't a YaKluu code", "This code is
  incomplete", "This code looks mistyped").

Format: bytes = `[0x01 version] ++ key(32) ++ crc32(version ++ key) as big-endian u32 (4)`.
Encode with **Crockford base32** (`data_encoding::BASE32_NOPAD` is not
Crockford; build a `data_encoding::Specification` with Crockford symbols
`0123456789abcdefghjkmnpqrstvwxyz`, padding none), lowercase, grouped in
4-character groups joined by `-`, prefixed `yakluu:`. Parse: trim; lowercase;
strip the `yakluu:` prefix (else `WrongPrefix`); delete every `-` and every
whitespace character; map Crockford look-alikes (`o`→`0`, `i`/`l`→`1`); decode
(failure or wrong byte length → `BadLength`); version must be `0x01` and the
CRC must match (else `Mistyped`).

- [ ] **Step 1: Write the failing tests** in `contact.rs` `#[cfg(test)]`:

```rust
fn k(b: u8) -> [u8; 32] { [b; 32] }

#[test] fn roundtrip() {
    let c = ContactCode { key: k(7) };
    let s = c.encode();
    assert!(s.starts_with("yakluu:"));
    assert_eq!(ContactCode::parse(&s).unwrap().key, k(7));
}
#[test] fn tolerant_of_spacing_case_and_dashes() {
    let s = ContactCode { key: k(9) }.encode();
    let messy = format!("  {}\n", s.to_uppercase().replace('-', " "));
    assert_eq!(ContactCode::parse(&messy).unwrap().key, k(9));
    let nodash = s.replace('-', "");
    assert_eq!(ContactCode::parse(&nodash).unwrap().key, k(9));
}
#[test] fn typo_is_mistyped() {
    let mut s = ContactCode { key: k(3) }.encode();
    let i = s.len() - 3;
    let flipped = if &s[i..i+1] == "a" { "b" } else { "a" };
    s.replace_range(i..i+1, flipped);
    assert!(matches!(ContactCode::parse(&s), Err(ContactError::Mistyped)));
}
#[test] fn wrong_prefix() {
    assert!(matches!(ContactCode::parse("hello"), Err(ContactError::WrongPrefix)));
}
#[test] fn truncated() {
    let s = ContactCode { key: k(1) }.encode();
    assert!(matches!(ContactCode::parse(&s[..20]), Err(ContactError::BadLength)));
}
```

- [ ] **Step 2: Run** `cargo test -p yakluu-net contact`. Expected: compile FAIL (no `ContactCode`).
- [ ] **Step 3: Implement** `ContactCode::encode` / `parse` and `ContactError` in `contact.rs` per the format above; re-export from `lib.rs`.
- [ ] **Step 4: Run** `cargo test -p yakluu-net contact`. Expected: 5 passed.
- [ ] **Step 5: Commit** `git add -A && git commit -m "feat(net): contact codes"`

### Task 2: Safety numbers

**Files:**
- Create: `crates/yakluu-net/src/safety.rs`

**Interfaces:**
- Produces: `pub fn safety_number(a: &[u8; 32], b: &[u8; 32]) -> String`, which
  returns e.g. `"48213 90127 55309 11846"`.

Algorithm: sort the two keys bytewise (so the order doesn't matter); `h =
SHA-256("yakluu-safety-v1" ++ lo ++ hi)`. For i in 0..4, take `h[i*5..i*5+5]`
as a big-endian 40-bit integer `mod 100000`, zero-padded to 5 digits. Join with
single spaces.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn symmetric() {
    assert_eq!(safety_number(&[1;32], &[2;32]), safety_number(&[2;32], &[1;32]));
}
#[test] fn format() {
    let s = safety_number(&[1;32], &[2;32]);
    let groups: Vec<_> = s.split(' ').collect();
    assert_eq!(groups.len(), 4);
    assert!(groups.iter().all(|g| g.len() == 5 && g.chars().all(|c| c.is_ascii_digit())));
}
#[test] fn differs_for_different_pairs() {
    assert_ne!(safety_number(&[1;32], &[2;32]), safety_number(&[1;32], &[3;32]));
}
```

- [ ] **Step 2: Run** `cargo test -p yakluu-net safety`. Expected: compile FAIL.
- [ ] **Step 3: Implement** `safety_number` in `safety.rs`; re-export.
- [ ] **Step 4: Run** `cargo test -p yakluu-net safety`. Expected: 3 passed.
- [ ] **Step 5: Commit** `git commit -am "feat(net): safety numbers"` (add the new file first).

### Task 3: Node: endpoint, pinned accept, connect with timeout

**Files:**
- Create: `crates/yakluu-net/src/node.rs`, `crates/yakluu-net/tests/net_e2e.rs`

**Interfaces:**
- Consumes: `ContactCode` (Task 1).
- Produces:
  - `pub const CONNTEST_ALPN: &[u8] = b"yakluu/conntest/1";`
  - `pub enum NetMode { Internet, LocalOnlyForTests }`. `Internet` turns on n0
    DNS discovery, pkarr-over-mainline-DHT discovery (iroh's DHT discovery
    feature), and the default n0 relays. `LocalOnlyForTests` has no discovery
    and no relays.
  - `pub struct Node` with
    `pub async fn start(secret: [u8; 32], mode: NetMode) -> Result<Node, NetError>`,
    `pub fn public_key(&self) -> [u8; 32]`,
    `pub fn my_code(&self) -> ContactCode`,
    `pub async fn local_addr_for_tests(&self) -> iroh::EndpointAddr` (or the iroh 1.x
    equivalent address type, with direct addresses filled in),
    `pub async fn connect(&self, peer: [u8; 32], addr_hint: Option<iroh::EndpointAddr>) -> Result<iroh::endpoint::Connection, NetError>`
    (20 s timeout, plain `connect`, never 0-RTT),
    `pub async fn accept_from(&self, peer: [u8; 32]) -> Result<iroh::endpoint::Connection, NetError>`
    (loops on incoming connections; any connection whose remote key ≠ `peer` is
    closed with error code 1 and reason `b"not paired"` and skipped; 120 s timeout),
    `pub fn path(&self, peer: [u8; 32]) -> PathKind` where
    `pub enum PathKind { Direct, Relay, Mixed, Unknown }`, mapped from iroh's
    per-remote connection-type information.
  - `pub enum NetError { Timeout, Unreachable, Rejected, Io(String) }`, with
    `Display` for Timeout/Unreachable: "Couldn't reach your partner. Make sure
    their app is open."

Use the iroh 1.x docs for exact builder method names. The endpoint registers
only `CONNTEST_ALPN`.

- [ ] **Step 1: Write the failing tests** in `tests/net_e2e.rs` (`#[tokio::test]`):

```rust
// helper: start two LocalOnlyForTests nodes with fixed secrets [1;32], [2;32]
#[tokio::test] async fn paired_peers_connect_directly() {
    let (a, b) = two_nodes().await;
    let b_addr = b.local_addr_for_tests().await;
    let acc = tokio::spawn({ let b = b.clone(); let ak = a.public_key(); async move { b.accept_from(ak).await } });
    let conn = a.connect(b.public_key(), Some(b_addr)).await.unwrap();
    acc.await.unwrap().unwrap();
    assert_eq!(a.path(b.public_key()), PathKind::Direct);
    drop(conn);
}
#[tokio::test] async fn unpaired_peer_is_rejected() {
    let (a, b) = two_nodes().await;
    let c = Node::start([3;32], NetMode::LocalOnlyForTests).await.unwrap();
    let b_addr = b.local_addr_for_tests().await;
    // b only accepts a; c tries to connect
    let acc = tokio::spawn({ let b = b.clone(); let ak = a.public_key(); async move {
        tokio::time::timeout(std::time::Duration::from_secs(3), b.accept_from(ak)).await } });
    let conn = c.connect(b.public_key(), Some(b_addr)).await.unwrap();
    let closed = conn.closed().await;
    assert!(format!("{closed:?}").contains("not paired"));
    assert!(acc.await.unwrap().is_err()); // accept_from still waiting → outer timeout
}
#[tokio::test] async fn offline_peer_times_out_with_friendly_error() {
    tokio::time::pause(); // lets the 20 s timeout elapse instantly if implemented via tokio::time
    let (a, _b) = two_nodes().await;
    let err = a.connect([9;32], None).await.unwrap_err();
    assert!(matches!(err, NetError::Timeout | NetError::Unreachable));
    assert!(err.to_string().contains("Make sure their app is open"));
}
```

(Make `Node: Clone` via an inner `Arc`.)

- [ ] **Step 2: Run** `cargo test -p yakluu-net --test net_e2e`. Expected: compile FAIL.
- [ ] **Step 3: Implement** `Node` in `node.rs` per the interface; re-export.
- [ ] **Step 4: Run** `cargo test -p yakluu-net --test net_e2e`. Expected: 3 passed. If `tokio::time::pause` doesn't work with iroh's internals, drop it and give the test a 25 s budget instead.
- [ ] **Step 5: Commit** `git commit -m "feat(net): node with pinned accept and timeouts"`

### Task 4: Test protocol and report

**Files:**
- Create: `crates/yakluu-net/src/conntest.rs`
- Modify: `crates/yakluu-net/tests/net_e2e.rs` (add tests)

**Interfaces:**
- Consumes: `Node`, `PathKind`, `NetError` (Task 3).
- Produces:
  - `#[derive(Serialize, Clone, Debug)] pub struct TestReport { pub path: PathKind, pub rtt_ms_median: f64, pub upload_mbps: f64, pub download_mbps: f64, pub verdict: String }`
    (`PathKind` derives `Serialize` as `"direct" | "relay" | "mixed" | "unknown"`).
  - `pub async fn serve_one(node: &Node, peer: [u8; 32]) -> Result<(), NetError>`:
    accepts from `peer` and answers one test session.
  - `pub async fn run(node: &Node, peer: [u8; 32], addr_hint: Option<EndpointAddr>, bytes: usize) -> Result<TestReport, NetError>`.
  - `pub const DEFAULT_TEST_BYTES: usize = 8 * 1024 * 1024;`

Protocol on one bi stream, with framing as a 1-byte tag plus fixed fields, big-endian:

- `0x01 Ping{seq u32}` → `0x02 Pong{seq u32}`, 20 times. The client times each
  round trip with `Instant` and takes the median.
- `0x03 Upload{len u64}` followed by `len` bytes → `0x04 Ack{}` when all are
  received. The client measures the time from the first byte to the Ack.
- `0x05 Download{len u64}` → the server writes `len` bytes. The client measures
  the time to receive them all.
- `0x06 Bye`.
- Mbps = `bytes * 8 / secs / 1e6`. The whole session has a 60 s timeout (→
  `NetError::Timeout`). An unexpected EOF or reset maps to
  `NetError::Io("Connection dropped during the test. Try again.")`.
- `path` = `node.path(peer)` sampled at the **end** of the test.
- `verdict` copy (exact):
  - Direct: "Direct connection ✓ Calls and screen share can run at full 1080p60."
  - Relay: "Connected through the backup relay. Messages will work, but calls are limited to 720p."
  - Mixed/Unknown: "Partly direct. Run the test again in a minute."

- [ ] **Step 1: Write the failing tests** (add to `net_e2e.rs`):

```rust
#[tokio::test] async fn full_test_reports_direct_and_positive_numbers() {
    let (a, b) = two_nodes().await;
    let b_addr = b.local_addr_for_tests().await;
    let srv = tokio::spawn({ let b = b.clone(); let ak = a.public_key(); async move { conntest::serve_one(&b, ak).await } });
    let r = conntest::run(&a, b.public_key(), Some(b_addr), 1024 * 1024).await.unwrap();
    srv.await.unwrap().unwrap();
    assert_eq!(r.path, PathKind::Direct);
    assert!(r.rtt_ms_median >= 0.0 && r.upload_mbps > 0.0 && r.download_mbps > 0.0);
    assert!(r.verdict.starts_with("Direct connection"));
}
#[tokio::test] async fn server_dropping_mid_test_gives_clear_error() {
    let (a, b) = two_nodes().await;
    let b_addr = b.local_addr_for_tests().await;
    let ak = a.public_key();
    let bb = b.clone();
    tokio::spawn(async move {
        let conn = bb.accept_from(ak).await.unwrap();
        let (_s, mut r) = conn.accept_bi().await.unwrap();
        let mut buf = [0u8; 5]; r.read_exact(&mut buf).await.ok(); // read first ping, then vanish
        conn.close(0u32.into(), b"bye");
    });
    let err = conntest::run(&a, b.public_key(), Some(b_addr), 1024 * 1024).await.unwrap_err();
    assert!(err.to_string().contains("Try again"));
}
```

- [ ] **Step 2: Run** `cargo test -p yakluu-net --test net_e2e`. Expected: new tests fail to compile.
- [ ] **Step 3: Implement** `conntest.rs` per the protocol; re-export the module.
- [ ] **Step 4: Run** `cargo test -p yakluu-net`. Expected: all tests pass.
- [ ] **Step 5: Commit** `git commit -m "feat(net): connection test protocol and report"`

### Task 5: Identity storage

**Files:**
- Create: `crates/yakluu-net/src/identity.rs`

**Interfaces:**
- Produces:
  - `pub trait KeyStore: Send + Sync { fn load(&self) -> Result<Option<[u8; 32]>, StoreError>; fn save(&self, key: &[u8; 32]) -> Result<(), StoreError>; }`
  - `pub struct KeychainStore { service: String, account: String }` with
    `KeychainStore::new("app.yakluu.conntest", "identity")`. It uses `keyring` 4.x
    and stores the key hex-encoded.
  - `pub struct MemoryStore` (a Mutex-held Option).
  - `pub struct FailingStore` (`#[cfg(any(test, feature = "test-util"))]`):
    every call returns `StoreError::Unavailable`.
  - `pub enum StoreError { Unavailable(String) }`, with Display "Couldn't
    access the system keychain: {0}".
  - `pub fn load_or_create(store: &dyn KeyStore) -> LoadedIdentity` where
    `pub struct LoadedIdentity { pub secret: [u8; 32], pub persisted: bool, pub warning: Option<String> }`.
    If the store fails, generate a fresh random key with `persisted: false`
    and set the warning to "Couldn't save your identity to the keychain. This
    session will work, but you'll get a new code next time." It never panics.

- [ ] **Step 1: Write the failing tests:**

```rust
#[test] fn creates_then_reloads_same_key() {
    let s = MemoryStore::default();
    let a = load_or_create(&s); let b = load_or_create(&s);
    assert!(a.persisted && b.persisted);
    assert_eq!(a.secret, b.secret);
}
#[test] fn keychain_failure_degrades_gracefully() {
    let id = load_or_create(&FailingStore);
    assert!(!id.persisted);
    assert!(id.warning.unwrap().contains("new code next time"));
}
```

- [ ] **Step 2: Run** `cargo test -p yakluu-net identity`. Expected: compile FAIL.
- [ ] **Step 3: Implement** `identity.rs` per the interface (`rand` for key generation).
- [ ] **Step 4: Run** `cargo test -p yakluu-net identity`. Expected: 2 passed.
- [ ] **Step 5: Commit** `git commit -m "feat(net): identity storage with keychain fallback"`

### Task 6: Tauri app: commands, UI, lockdown

**Files:**
- Create: everything under `apps/conntest/` listed in File Structure; add `apps/conntest/src-tauri` to workspace members.

**Interfaces:**
- Consumes: `Node`, `NetMode::Internet`, `ContactCode`, `safety_number`, `conntest::{serve_one, run, DEFAULT_TEST_BYTES, TestReport}`, `KeychainStore`, `load_or_create`.
- Produces: Tauri commands (all `async`, returning `Result<_, String>` with user-facing messages):
  - `get_my_code() -> MyInfo { code: String, warning: Option<String> }`
  - `pair(code: String) -> PairInfo { safety_number: String }`. This parses the
    code and rejects your own key with "That's your own code. Paste your
    partner's code." It stores the peer in app state and starts a background
    `serve_one` loop for that peer (restarted after each session), so either
    side can press Start.
  - `run_test() -> TestReport`, which errors with "Pair with your partner first."
    if no peer is set.
  - The event `path-changed` with payload `"direct" | "relay" | "mixed"`,
    emitted when `node.path(peer)` changes (polled every 1 s while paired).

App state: `tokio::sync::Mutex<AppState { node: Node, peer: Option<[u8;32]> }>`,
created at startup with `load_or_create(&KeychainStore::new(..))` and
`Node::start(secret, NetMode::Internet)`.

Lockdown (`tauri.conf.json` and `capabilities/default.json`):
- CSP `default-src 'self'; img-src 'self' data:; style-src 'self'; script-src 'self'; connect-src ipc: http://ipc.localhost`
- Capabilities: `core:default`, `core:event:default` plus only the three app
  commands. No shell, fs, http, or opener plugins.
- Bundle identifier `app.yakluu.conntest`; product name "YaKluu Connection Test".

UI (`index.html`, `main.ts`, `style.css`), a single page in the mockup's dark
palette (`--bg:#14161b; --panel:#1b1e25; --accent:#7c9cff; --ok:#3fcf8e; --warn:#f2b84b`):
1. "Your code" box with the code and a Copy button. Any `warning` shows as an amber note.
2. "Paste your partner's code" textarea and a **Pair** button, which shows the safety number with the copy "Read these out loud to each other. If they match, nobody swapped your codes."
3. A **Start test** button (disabled until paired). While it runs, it shows "Testing… (up to a minute)".
4. Results: a large badge (green DIRECT / amber RELAY / grey MIXED), the verdict
   text, RTT in ms, and upload/download in Mbps (1 decimal), plus a live path
   badge driven by `path-changed`.
5. Errors show inline in red under the relevant section, and the buttons
   re-enable.

- [ ] **Step 1: Write the failing test** for the command logic, in `src-tauri/src/commands.rs` `#[cfg(test)]`. Factor the logic into plain async fns (`pair_impl(state, code)`, `run_test_impl(state)`) so they're testable without a window:

```rust
#[tokio::test] async fn pairing_with_own_code_is_rejected() {
    let st = test_state().await; // LocalOnlyForTests node, MemoryStore
    let own = st.lock().await.node.my_code().encode();
    let err = pair_impl(&st, own).await.unwrap_err();
    assert_eq!(err, "That's your own code. Paste your partner's code.");
}
#[tokio::test] async fn run_before_pair_is_friendly() {
    let st = test_state().await;
    assert_eq!(run_test_impl(&st).await.unwrap_err(), "Pair with your partner first.");
}
#[tokio::test] async fn pair_returns_safety_number() {
    let st = test_state().await;
    let other = ContactCode { key: Node::start([5;32], NetMode::LocalOnlyForTests).await.unwrap().public_key() };
    let info = pair_impl(&st, other.encode()).await.unwrap();
    assert_eq!(info.safety_number.split(' ').count(), 4);
}
```

- [ ] **Step 2: Run** `cargo test -p yakluu-conntest`. Expected: compile FAIL.
- [ ] **Step 3: Implement** the commands, state, startup, conf, capabilities, and UI as specified.
- [ ] **Step 4: Run** `cargo test -p yakluu-conntest`. Expected: 3 passed. Then `cd apps/conntest && npm install && npm run build`. Expected: Vite build succeeds with no TS errors.
- [ ] **Step 5: Smoke-check the UI** by serving `apps/conntest/dist` with a stubbed `window.__TAURI_INTERNALS__` (return a fake code and a fake Direct report) and taking a Playwright screenshot of the result state. Expected: no console errors, and the code, safety number, and result badge render.
- [ ] **Step 6: Commit** `git commit -m "feat(conntest): Tauri app with pairing and test UI"`

### Task 7: CI builds and README

**Files:**
- Create: `.github/workflows/build.yml`, `README.md`

`build.yml`:
- Job `test` on `ubuntu-latest`: `cargo test --workspace` (install the Tauri
  Linux deps: `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev`).
- Job `bundle`, a matrix of `macos-latest` (target `universal-apple-darwin`; add
  both rust targets) and `windows-latest`: setup node 22, `npm ci` in
  `apps/conntest`, then `tauri-apps/tauri-action@v0` with
  `projectPath: apps/conntest`, `args: --target universal-apple-darwin` on mac,
  and no signing secrets. It uploads the `.dmg` and the `.msi`/`-setup.exe` as
  workflow artifacts named `yakluu-conntest-macos` / `yakluu-conntest-windows`.
- Triggered on push to `main` and `workflow_dispatch`.

`README.md` copy (plain language, for both people):
1. What the test does: one paragraph.
2. Download: Actions → latest run → artifacts.
3. **Mac first launch:** open the .dmg, drag the app to Applications, try to open
   it, then go to System Settings → Privacy & Security → "Open Anyway".
4. **Windows first launch:** SmartScreen → "More info" → "Run anyway".
5. Steps: both open the app → swap codes (any messenger is fine; codes aren't
   secret) → Pair → read the safety numbers to each other → one person presses
   Start test → send the results screenshot back.
6. What the results mean: copy the three verdict strings from Task 4.

- [ ] **Step 1: Write** `build.yml` and `README.md` as specified.
- [ ] **Step 2: Verify locally** with `cargo test --workspace` (expected: all pass) and validate YAML with `python3 -c "import yaml,sys;yaml.safe_load(open('.github/workflows/build.yml'))"` (expected: no error).
- [ ] **Step 3: Commit** `git commit -m "ci: macOS and Windows builds; README"`
- [ ] **Step 4: Hand-off note.** CI only runs once the repo is pushed to GitHub. Tell the user this and ask whether to create or push to a GitHub repo. Do not push without asking.
