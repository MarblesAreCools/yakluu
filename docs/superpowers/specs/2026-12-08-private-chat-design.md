# Private Chat App — Design

App name: **YaKluu**. Date: 2026-12-08.

## Intent

A private desktop app for direct messaging and calling, Discord-DM style. It
starts with **two people, one on macOS and one on Windows, in different
countries**, possibly a few more friends later, with **at most 6 people using it**. Each pair of people talks in a
**DM**: text, pictures, videos, link embeds, and calls with screen share.

**Threat model (from the user):** the worry is **outside attackers** who hack the
app or the network to steal and leak messages. The people using it trust each
other, so screenshots and saving are allowed.

**No server (from the user):** nothing the user has to run or pay for. Free
public relays are acceptable for connecting the two computers. They can't read
content, but they (and n0's discovery service) do see metadata: which keys talk
to each other, IP addresses, timing, and sizes.

**Out of scope:** malware already running on a user's computer as that user. It
can read the screen and keyboard whatever the app does.

## Goals

- **1:1 DMs** with display names, message history, image and video sharing, and
  link embeds, all **end-to-end encrypted** and sent **directly between the two
  computers**.
- **1:1 calls** inside a DM: voice with push-to-talk, smooth connections, and a
  call timer; camera video (FaceTime-style); and **screen share at up to 1080p /
  60 fps**, choosing **a whole screen or a single window**. Calls are end-to-end
  encrypted.
- Native desktop app for **Windows and macOS**, built in **Rust**.
- Retention limit: each DM keeps at most **1000 unpinned messages**, and the
  oldest are deleted automatically. **Pinned messages are never auto-deleted and
  have no limit.**

## Non-goals (for now)

- **Group chats and group calls.** DMs only. The design shouldn't make groups
  impossible later, but nothing is built for them.
- **Any server run by the user**, including accounts, message storage, or a TURN
  server.
- 4K screen share.
- Linux, Android, and a native iOS app. (Phones are covered by the phone web app;
  see Phones below.)
- More than one device per person (see Identity).

## Anti-goals

- Anyone outside the conversation, including relay operators, can read messages,
  files, or calls.
- Homemade cryptography. Only well-reviewed protocols and libraries.
- A heavy, slow app.
- Calls that stutter or drop on ordinary home internet.

## Constraints and consequences

- **Messages arrive only when both people are online.** With no server to hold
  them, a message sent while the other person is offline waits in the sender's
  outbox and is delivered when both apps are running. The UI must make this
  obvious (sent / waiting / delivered). The user accepted public relays knowing
  this.
- **Direct first, relay as backup (user's decision):** apps always try a direct
  connection first (hole punching, UPnP/NAT-PMP port mapping). The relay is used
  only when no direct path works, for example when both sides are behind
  carrier-grade NAT. Discovery (finding each other's current address by key) uses
  n0's DNS discovery plus the public BitTorrent mainline DHT via pkarr, for
  redundancy (my call).
- **Relay notice (user's request):** whenever a contact is connected through the
  relay rather than directly, the app says so clearly. The DM header shows a
  "Relay" badge and a dismissible banner ("Connected through backup relay:
  slower connection, calls limited to 720p"). During a call there's a persistent
  relay indicator next to the call timer. When the connection upgrades to direct,
  a brief "Direct connection restored" notice appears and the badge goes away.
- **n0 public infrastructure:** iroh's free public relays and discovery service
  (run by n0) let apps find each other by key and connect when a direct path
  fails. n0 describes these as for development and testing: rate-limited, with
  no uptime guarantee. This is a known dependency risk. If they go away, the
  fallback is a self-hosted iroh relay, which is a small server. Most home
  connections connect directly, so the relay mainly helps with finding each other.
- **Relay path quality:** the relay carries traffic over TCP/WebSocket, so calls
  on a relay suffer head-of-line blocking. *My call:* on a relay, calls cap at
  720p30 screen share and camera, and drop to audio-only if even that stutters.
- 1080p60 screen share needs about 6–8 Mbps upload from the sharer.
- **Unsigned builds (user's decision for now).** macOS: ad-hoc signed, so the
  user approves it once in System Settings, and mic/camera/screen-recording
  permissions may need re-granting after updates. The database key must survive
  updates: store it so keychain access rules don't break across rebuilds, and
  test this explicitly. An Apple Developer ID ($99/yr) can be added later without
  other changes. Windows: a one-time SmartScreen "unknown publisher" warning.

## Approaches considered

UI and app shape:

1. **Rust core + web UI in the system webview (Tauri 2).** Chosen by the user.
   Crypto, networking, storage, and media capture run in Rust; the interface is
   HTML/CSS/TS in the OS webview. Small and fast, and video, embeds, and rich text
   come nearly free.
2. Fully native Rust GUI (Slint/iced/egui). Rejected: months more work for inline
   video, embeds, and capture previews.
3. Electron. Rejected: heavy.

Connecting the two computers without a server of your own:

1. **iroh with public relays.** Chosen by the user. Peers dial each other by
   public key over QUIC, with NAT hole punching. The relays only forward encrypted
   packets when a direct path fails.
2. Nothing in the middle (same Wi-Fi or manual port forwarding). Rejected:
   unreliable away from home.
3. Running a small server (accounts, offline message storage, TURN). Rejected by
   the user.

Calls: peer-to-peer (chosen by the user), 1080p60 max (chosen by the user).

## Architecture

```
 ┌─────────── Your app (Tauri 2) ───────────┐            ┌──── Their app ────┐
 │ Web UI (TS) ◄─IPC─► Rust core            │            │                   │
 │                     • identity keys      │  iroh QUIC │                   │
 │                     • iroh node          │◄──────────►│                   │
 │                     • encrypted local DB │ direct, or │                   │
 │                     • outbox + sync      │ via public │                   │
 │                     • calls, capture, PTT│ relay      │                   │
 └──────────────────────────────────────────┘            └───────────────────┘
```

Every app is a self-contained node. There's no backend.

## Identity and adding contacts

- On first launch the app creates a keypair (the iroh node key, which is the
  person's identity) and asks for a display name.
- **Adding someone:** exchange contact codes. Scan a QR code when you're
  together, or paste a code sent some other way. Each contact code holds the
  public key. Both sides show a **safety number** to compare, which rules out
  anyone swapping codes in transit.
- Only added contacts can connect. The app rejects connections from unknown keys.
- **One device per person (my call).** Multi-device sync without a server is real
  work. A person who switches computers can move their identity with an encrypted
  export file (my call, stage 5).
- **Lost computer (my call):** full re-pairing as a new identity, by QR code in
  person or a code sent out-of-band, with a fresh safety-number check. The old
  contact is marked "retired" and its history stays read-only. There's no
  automatic key-change flow, since that would reopen trust-on-first-use.
  The identity export (stage 5) keeps the same key, so it avoids re-pairing.

## DMs, files, and embeds

- **Encryption:** the iroh connection is end-to-end encrypted QUIC (TLS 1.3),
  authenticated with both people's keys, with forward secrecy per connection.
  Relays see only ciphertext (plus metadata, see Intent). **0-RTT must be
  disabled** for app data (it isn't forward-secret or replay-safe). *My call:* this is the E2EE layer for v1, so no
  separate MLS or Signal-protocol layer is needed for a direct 1:1 link. The
  builder must make sure the peer key is pinned to the contact, with no
  trust-on-first-use beyond the pairing step.
- **Running in the background (my call):** closing the window keeps the app in
  the system tray, and it launches at login (on by default, can be turned off).
  This keeps it reachable so outbox messages and calls get through. OS
  notifications work while it's hidden.
- **Offline handling:** an outbox per contact. When the two connect, they sync:
  undelivered messages, edits, deletes, reactions, pins. Status shows sent,
  waiting, or delivered.
- **Images and videos:** sent directly over the connection (iroh-blobs or
  equivalent), resumable if interrupted. Thumbnails are generated by the sender.
  *My call:* 2 GB per-file limit.
- **Embeds:** the **sender's** app fetches the link preview (title, description,
  thumbnail) and sends it with the message. Playable embeds (YouTube etc.) are
  **click-to-load** (my call): nothing contacts the third-party site until the
  viewer clicks play.
- **Saving media (user's request):** any image, video, GIF, or file in a chat
  can be saved to disk, Discord-style: a download button on hover, right-click
  → "Save image/video as…", and drag-and-drop out of the window. Files go to the
  user's chosen folder (Downloads by default). Saved copies are ordinary files
  outside the app's encryption, and the "How it works" screen says so.
- **Custom emoji (user's request):** each person can upload their own emoji (PNG,
  GIF, APNG, WebP, animated allowed; *my call:* up to 512 KB each, resized to
  128×128). Your emoji sync to your contacts over the encrypted connection, so
  both of you can use them in messages (`:name:`) and reactions. Rename and
  delete from Settings → Emoji. *My call:* no hard limit, but a soft limit of 200
  per person keeps sync small.
- **GIFs (user's request):**
  - A GIF button in the composer opens a picker with **search** (via a GIF
    provider API such as GIPHY or KLIPY, the builder picks), **favorites**
    (starred GIFs, stored locally), and **your own uploaded GIFs**.
  - *Privacy (my call):* the search query goes to the GIF provider, so that
    provider sees what you searched and your IP, and the picker shows a one-line
    note saying so. When you pick a GIF, **your app downloads it and sends the file
    itself** over the encrypted connection. The recipient never contacts the GIF
    provider, and the provider never learns who received it.
  - GIFs autoplay inline, and can be saved and favorited like other media.
  - Search can be turned off in Settings (favorites and uploads still work).
- **Message actions (my calls):** edit and delete your own messages, reply, and
  react with emoji. Either person can pin or unpin.
- **Local storage:** encrypted database (SQLCipher or equivalent), with the key in
  the OS keychain (Windows Credential Manager / macOS Keychain).

## Retention and pins

- Per DM: keep the **1000 most recent unpinned messages**. When message 1001
  arrives, the oldest unpinned message is deleted, along with its files.
- Both apps enforce the limit locally. **Convergence rule (my call):** a pin
  always wins. If one side pinned a message that the other side already trimmed,
  the pinning side sends the message and its files back during sync. After every
  sync, both sides recompute the window from the same inputs (message IDs and
  timestamps, pin state as a last-writer-wins value), so they end up identical.
- **Pinned** messages don't count toward the 1000 and are never auto-deleted.
  There's no limit on pins.
- Unpinning puts a message back in the count. If it's older than the newest
  1000, it's removed at the next daily trim, not instantly, so nobody wipes
  history by accident (my call).
- Only real messages count. Edits and reactions don't, and deleting a message
  frees its slot.
- This limits storage on both computers. It can't stop someone with a modified
  app from keeping copies, which is fine because both people are trusted.

## Calls (peer-to-peer, end-to-end encrypted)

- **Starting:** either person starts a call from the DM; the other's app rings.
  Calls need both people online.
- **Encryption:** media flows inside the authenticated, encrypted peer link (or,
  if WebRTC is used, its DTLS fingerprints are exchanged over the iroh
  connection, which authenticates them). Relays can't listen in.
- **Push-to-talk (my call):** a global key or mouse button that works while
  other apps such as games are focused, and is **passed through** to them, not
  swallowed. This uses low-level input hooks on Windows and needs the Input
  Monitoring permission on macOS. Voice-activity mode is the alternative. The key
  is configurable.
- **Audio:** Opus, with echo cancellation and noise suppression.
- **Call timer:** shows how long the call has been going.
- **Camera:** either person can turn on video.
- **Screen share:** native capture in Rust (ScreenCaptureKit on macOS, Windows
  Graphics Capture on Windows), with a picker showing live thumbnails of each
  **screen and window**. Presets: **1080p60** (default) and 720p30. Hardware
  encoding where available. Quality adapts automatically if the connection can't
  sustain 1080p60 (e.g. on a relay). *My call:* system audio with screen share
  comes later.
- **Media pipeline (builder's decision, spike at the start of stage 3):**
  requirements: works through iroh's direct path *and* its relay fallback (there
  is no TURN server); native capture with the picker; smooth 1080p60; no raw
  frames over Tauri IPC (1080p60 RGBA is ~500 MB/s). Candidates: (a) libwebrtc
  with signaling over iroh and its packets carried over the iroh connection, or
  (b) Opus plus hardware H.264/HEVC sent over iroh QUIC datagrams, with our own
  jitter buffer and congestion control, and native or WebCodecs rendering. Test
  both platforms before choosing.

## "How it works" notice (user's request)

A plain-language screen shown **on first launch** and any time from **Settings →
How it works**. It explains:

- **What's protected:** end-to-end encryption, no server storing chats, verified
  contacts with safety numbers, the encrypted local database and optional PIN,
  the 1000-message cleanup with pins kept, and safe links and files.
- **The honest limits:** both apps must be online for messages to arrive; the
  backup relay (can't read content, but sees that two computers are connected,
  and is slower, shown by the RELAY badge); screenshots are allowed; malware on
  your own computer is out of scope; a lost PIN or computer means messages can't
  be recovered; updates are signed; saved images and videos are normal files
  outside the app's protection; GIF search goes to the GIF provider.

There's a "Security details" link to a longer page, plus a "don't show again"
checkbox. The draft is in `docs/ui/mockup.html` (screen 6).

## Hardening against attackers

Screenshots and screen recording are **allowed** (user's decision). Effort goes
into stopping outsiders:

- **Network attackers and relays:** everything is encrypted end to end and
  authenticated by pinned keys. Connections from unknown keys are closed right
  after the handshake, before any app protocol runs, and connection attempts are
  rate-limited to blunt flooding.
- **Malicious content:** messages, filenames, and embed data are rendered as
  plain text or sanitized markup, never raw HTML. The webview has a strict Content
  Security Policy with no remote scripts, and embeds run in sandboxed iframes only
  after a click. Media is decoded by the platform's media stack, not by custom
  parsers. Incoming file sizes and types are checked.
- **Locked-down app:** Tauri capabilities expose only the specific Rust commands
  the UI needs (no shell, no arbitrary file access). Keys never reach JavaScript,
  with one exception: a paired phone's own device key lives in the phone web
  app's storage. It only identifies that phone to its computer, which can remove
  it at any time; it can't read anyone's messages anywhere else.
  The crypto and network code is memory-safe Rust.
- **Stolen laptop:** local database encrypted, with keys in the OS keychain.
  On its own, that protects against disk theft but not other programs running as
  the same user. **Optional PIN (my call): real encryption, not just a lock
  screen.** The PIN, stretched with Argon2id, wraps the database key. A forgotten
  PIN means the data is gone, and the app warns about this when you set one. On
  macOS, Touch ID can unlock it as a convenience.
- **Fake updates:** updates are signed, and the app refuses unsigned ones. *My
  call:* distributed as GitHub releases via the Tauri updater.
- **Notifications** show no message text by default ("New message from Sam").
- **Dependencies:** `cargo audit` and `npm audit` in CI, with lockfiles pinned.

## Build stages

0. **Connection test (first deliverable):** a tiny Tauri app for both platforms.
   It pairs the two computers by code, then reports whether they connected
   directly or only through the relay, the round-trip time, and a short
   throughput test. Both people run it from their homes. The
   result tells us how much the relay fallback matters before building the rest,
   and it's the seed of stage 1's networking.
1. **Foundation:** app shell on Windows and macOS, identity, contact pairing with
   safety numbers, iroh connection, encrypted local DB, text DMs with outbox and
   sync, edits/deletes/replies/reactions, retention and pins, and baseline
   hardening (CSP, sanitizing, keychain).
2. **Media in chat:** image and video transfer, inline playback, embeds, save to
   disk, GIF picker (search, favorites, uploads), custom emoji with sync.
   *Shipped first (2026-12-10): photos, videos and files on computers and phones,
   and the full emoji picker — see `2026-12-10-media-design.md` and
   `2026-12-10-emoji-design.md`. GIFs, link previews and custom emoji come later.*
3. **Voice:** media-pipeline spike, 1:1 calls with ringing, push-to-talk, call
   timer.
4. **Video and screen share:** camera, native screen/window picker, 1080p60,
   adaptive quality.
5. **Polish and hardening:** app lock, signed updates, identity export, installers,
   optional code signing, security review.
6. **Phones (2026-12-10):** a home-screen web app that remote-controls your own
   computer. See Phones below. (The earlier sideloaded iOS plan is superseded.)

## Phones (2026-12-10)

Both people chat mostly on iPhones and won't pay for Apple's developer program,
so instead of a native iOS app there's a **phone web app**, installed from
Safari to the Home Screen. Each person's computer is their mailbox: the phone is
a remote control for its own computer over an end-to-end encrypted iroh
connection (protocol `yakluu/remote/1`, relay-only in the browser). Pairing is a
QR code from Settings → Phones (10 minutes, single use). The computer sends
Web Push notifications ("New message from X", never the text) and stays awake
while phones are paired. Full design:
[`2026-12-10-iphone-design.md`](2026-12-10-iphone-design.md). Install guide:
[`docs/iphone-install.md`](../../iphone-install.md).

## iOS (superseded by Phones above; kept for the record)

Tauri 2 can build for iOS, and the Rust core (identity, iroh, storage, sync) can
be shared, so iOS is feasible. **The user won't pay $99/yr**, so iOS is
installed for free by sideloading:

- **SideStore (user's route):** each person signs the app with **their own free
  Apple ID**. SideStore re-signs it on the phone automatically every 7 days (free
  signing expires after 7 days). Setup needs a computer once (Mac or Windows),
  and after that refreshes happen on the phone. If a refresh is missed, the app
  won't open until it's refreshed again, but no data is lost. On the Mac, the
  user can also install straight from Xcode with a free Personal Team.
- **The build produces an unsigned `.ipa`** (CI artifact or local build) for
  SideStore to sign. No App Store, no TestFlight, no paid account.
- **Free-signing limits to design around:**
  - No push notifications, and therefore no VoIP push or CallKit wake-ups.
    That matches the no-server design anyway.
  - App Groups reportedly work on free accounts, which matters for the screen
    share extension. **Verify against Apple's "Supported capabilities (iOS)"
    page** at the start of stage 6.
  - A limited number of sideloaded apps and app IDs per free Apple ID.
- **Messages and calls only arrive while the app is open on screen.** iOS
  suspends background apps, and with no push nothing can wake it. The iPhone
  catches up (outbox sync) whenever the app is opened. The UI should make that
  clear.
- **Screen share *from* iPhone** needs a ReplayKit broadcast extension (extra
  work). **Viewing** a screen share on iPhone is fine.
- Push-to-talk works in-app only (system PushToTalk needs push).

Plan: stage 6, after the desktop app works. The core is built portable from the
start.

## Additions (user request, 2026-12-08)

- **Profile pictures:** each person picks an image. The app crops it to a
  square, re-encodes it at 256×256 (which also strips metadata and any embedded
  content), and limits it to 300 KB. It syncs to contacts over the encrypted
  connection whenever it changes. Static images only for now; animated avatars
  come later.
- **Animated UI:** new messages slide in, reactions pop, modals and banners ease
  in and out, connection badges cross-fade, and the sidebar has hover and
  selection transitions. Animation respects the OS "reduce motion" setting.
- **UI framework (builder's call):** Svelte 5 + Vite + TypeScript, for its
  built-in transitions.
- **Stage 1 test approach:** Rust unit and two-node integration tests, plus
  Playwright UI tests against a mocked backend with screenshots. A real two-app
  run happens on the user's machines via CI installers.

## Left to the builder

- The media pipeline choice (see Calls).
- UI framework inside the webview (Svelte/React/Solid), styling, layout.
- Sync protocol details (message IDs, ordering, conflict handling for
  edits/pins).
- Database schema.
- Testing strategy and CI for both platforms.
