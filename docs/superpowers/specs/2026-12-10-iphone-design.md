# YaKluu on iPhone (home-screen web app) — design

## Why

Both people chat mostly on their iPhones. A native iPhone app needs $99/year or
a re-install every 7 days (free Apple ID, or Xcode — which her Windows PC
can't run), so both are out. A home-screen web app is free, never expires and
can show notifications.

## What the user decided

- iPhone version = a **web app added to the home screen** (Safari → Share →
  Add to Home Screen). No App Store, no Apple account, no renewals.
- **Each person's computer is their mailbox** (option 2). The phone is a remote
  for its owner's computer: it shows the computer's chats and sends through
  it. The computer keeps doing the real messaging with the other computer.
- The computers must stay **on, awake and online**. The desktop app keeps the
  computer from sleeping while it's plugged in and a phone is paired (macOS
  IOPMAssertion / Windows SetThreadExecutionState; a setting, on by default —
  my call), so nobody has to change system settings. A closed MacBook lid
  still sleeps, update restarts and a FileVault login screen still take the
  computer offline; the phone shows that honestly ("Your computer is offline
  since 14:02").
- Phones work from anywhere (mobile data, any Wi-Fi), no router setup.
- Order: this stage comes right after the pins panel, before photos/videos and
  calls.
- The computers are not laptops that get closed or carried: they stay on at
  home (user, 2026-12-10).
- Hosting under a **dedicated free GitHub organization** (user agreed,
  2026-12-10); the user creates it and tells us its name.

## Goals

- Pair a phone with your own computer once: computer: Settings → Phones →
  Pair a phone shows a QR code; the phone **first installs the web app**, then
  scans the code with a scanner **inside the web app** (camera via
  getUserMedia). Scanning with the Camera app would open Safari, whose storage
  is separate from the home-screen app. Fallback: a long text code (~70
  characters) the person can copy over, since a short code can't carry the
  computer's key without a lookup server (my call).
- On the phone: the chat list, full history (paged from the computer), pins
  panel, send, reply, edit, delete, react, pin — the same features as the
  desktop, laid out for a phone screen (chat list → chat screen, back button,
  long-press instead of right-click, safe areas, on-screen keyboard).
- **Notifications on the phone** when a message arrives, even with the app
  closed: the computer sends a Web Push to the phone. Text follows the existing
  rule: "New message from X", never the message text.
- **Unread counts move into the computer's core and are saved** (today they
  live only in the desktop window's memory). Reading a chat on either the phone
  or the computer clears it on both (my call: shared, like Discord).
- Phone app-icon badge (Badging API): exact while the app is open. While it's
  closed it can only go up — each push carries the new total — because iOS
  forbids silent pushes that could clear it; it corrects itself on opening (my
  call, accepted limit).
- Clear states on the phone: "Connecting to your computer…", "Your computer is
  asleep or offline — you can read what's loaded, sending is paused".
- Computer: Settings → Phones lists paired phones with "Remove" (revokes it at
  once).
- Free hosting of the web app on GitHub Pages from the public repo, with an
  install guide page.

## Non-goals

- Photos/videos (next stage; this stage just doesn't break when they come).
- Calls on the phone.
- Messages stored or sent from the phone while its computer is off (no
  phone-side queue in v1; the composer explains why it's paused).
- Android (works in principle, not tested).
- A phone without a computer.

## Anti-goals

- Any server of ours that stores messages. Relays (n0) and Apple's push
  service only carry encrypted traffic.
- Anything that lets someone who isn't paired read or send as you.
- The phone becoming a second identity the other person has to trust: to her
  computer, a message you send from your phone comes from your computer, as now.

## Constraints

- Same Svelte UI codebase, built twice: the desktop app (Tauri `invoke`) and a
  web build whose `invoke` goes over the network to the paired computer.
- iroh compiled to WebAssembly for the browser. Browser iroh is **relay-only**
  (no UDP from a browser sandbox), so phone ↔ computer always goes via the n0
  relay. Fine for text.
- iOS home-screen web apps: no background running; Web Push only when added to
  the home screen (iOS 16.4+); every push must show a notification; storage in a
  woken service worker is unreliable — so the phone stores nothing it needs
  from a push.
- The computer side is the existing Tauri app (Rust); it sends Web Push itself
  (VAPID, encrypted payload) — no server of ours.
- Hosting: GitHub Pages (HTTPS, free). The page's code is the trust root for
  the phone: anyone who can change the repo's Pages content could change the
  phone app. Its storage is shared with every other Pages site on the same
  `<account>.github.io` origin, and the phone's iroh key lives there as bytes
  (iroh needs the raw key, so a non-extractable WebCrypto key isn't possible).
  The main spec's "keys never reach JavaScript" does not hold on the phone;
  the How it works page says so.
- Free: no paid services.

## Approaches (for the phone ↔ computer link)

1. **iroh in the browser, relay-only (chosen).** Same keys, same encryption and
   relays the app already uses; the computer accepts the phone like it accepts
   a contact, on its own protocol. Cost: a WebAssembly build of part of our
   networking, and the relay is always in the path.
2. WebRTC between phone and computer: needs a signalling server of ours.
   Rejected (no servers).
3. A web server on the computer: needs port forwarding or a tunnel service.
   Rejected (router setup / third party).

## Design

### Pairing and trust
- The computer makes a one-time pairing offer: its iroh address + a random
  secret, valid 10 minutes, shown as a QR code and a short typed code.
- The phone generates its own iroh key (kept in the web app's storage), connects
  on ALPN `yakluu/remote/1`, proves the secret, and the computer stores the
  phone's key in a "devices" table. From then on only listed device keys are
  accepted on that protocol. Remove = delete the row and drop its connection.
- The phone shows the computer's safety code during pairing so the person can
  see they paired with their own computer.

### Remote protocol
- Request/response frames for exactly the commands the UI already uses
  (`initial_state`, `messages`, `pinned`, `send`, `edit`, `delete`, `react`,
  `pin`, `set_viewing`, …), plus a server→phone event stream carrying the same
  `ui-event`s the desktop UI gets. The computer runs them through the same
  `*_impl` functions as the Tauri commands, so behaviour is identical.
- Not available remotely: identity/keys, autostart, profile picture changes?
  (builder: allow profile edits; never identity export or device management).

### Notifications
- The phone subscribes to Web Push (after the person taps "Turn on
  notifications" — iOS needs a tap) and sends the subscription to its computer.
- When a message arrives and that phone isn't currently connected and viewing
  the chat, the computer sends a push: "New message from X". Throttled like
  desktop notifications (8 s per contact). Tapping opens the web app on that
  chat.

### The web app
- Built from the same Svelte code with a phone layout (≤ 600 px: one screen at
  a time). Installed from GitHub Pages; manifest + icons + service worker (for
  push and offline start-up only).
- Keeps only its device key and the pairing info locally; everything else is
  loaded from the computer when opened.

### Hosting and integrity
- Served from a **dedicated free GitHub organization** whose github.io origin
  hosts nothing but YaKluu, so no other site shares the phone app's storage.
- Published by a CI job on merges to main only; main protected (no force
  pushes; only the owner, with 2FA, can push).
- The How it works page states that the phone app's code comes from GitHub
  Pages.

### Phone lock (my call)
- v1 relies on the iPhone's own passcode/Face ID. An optional in-app lock
  (passkey/Face ID via WebAuthn) is a later addition.

### Docs to update
- Main spec: Web/iOS no longer a non-goal; "one device per person" becomes
  "one identity per person, with paired phones"; "keys never reach
  JavaScript" gets the phone exception. How it works page likewise.
- A separate, slimmer client crate for the browser (iroh `wasm_browser`,
  relay-only, n0 DNS lookup, single-threaded); `yakluu-net` stays desktop-only.

## Left to the builder

- WASM build details (iroh `wasm_browser`), frame format, QR library.
- Exact phone layout within the existing style.
- Tests: Rust tests for pairing/revocation and the remote command dispatcher
  (two in-process nodes); Playwright on a phone viewport (iPhone emulation)
  with the mock backend; a real check of the WASM client against the desktop
  app.

## Calls made without the user (check these)

- Pairing via a QR scanner inside the installed web app; a long copyable code
  as fallback.
- Unread counts saved on the computer and shared between phone and computer.
- Phone badge exact while open; while closed it can only go up.
- The desktop app keeps a plugged-in computer awake while a phone is paired
  (setting, on by default).
- No extra in-app lock in v1; the iPhone passcode/Face ID protects it.
- Notifications keep the "New message from X" rule.
