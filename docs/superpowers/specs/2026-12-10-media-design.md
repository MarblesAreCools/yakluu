# Pins panel, photos, videos and files — design

Builds on `2026-12-08-private-chat-design.md` (stage 2, "Media in chat"). Where
this document and that one disagree, this one wins.

## Why

The user and one other person use YaKluu as their everyday chat. Texting works
between their two computers. They want what they're used to from Discord:

1. A pin button that lists **every** pinned message, not just the latest one.
2. Sending photos and videos (and, my call, any other file) in the chat.

Success: she sends a phone video or a screenshot, it shows up in the chat like
on Discord, plays inline, and nothing about it leaves the two computers.

## Goals

- Pins panel: a 📌 button in the chat header with a count. It opens a list of
  all pinned messages in that chat, newest first, including ones far back in
  history. Each row shows sender, time, text (and a thumbnail if it has
  media), an **Unpin** button, and clicking the row jumps to the message
  (loading older history as needed, then flashing the message). The existing
  pinned bar stays and opens the same panel.
- Attach from a 📎 button, by drag-and-drop onto the chat, or by pasting
  (e.g. a screenshot). Up to **10 files per message**, each up to **100 MB**
  (user's limit; replaces the old spec's 2 GB). Optional caption (the normal
  message text).
- Photos (PNG, JPEG, GIF, WebP) show inline, sized to fit; GIFs animate.
  Clicking opens a full-window viewer (Esc closes, arrows step through that
  message's images).
- Videos show inline with a poster frame and play in place with normal
  controls. Formats the webview can't play show as a file card instead.
- Any other file shows as a file card: icon, name, size, Save.
- Progress while sending and receiving (bar + percent on the attachment).
  Sending can be cancelled, which deletes the message.
- Save to disk: right-click an attachment → "Save as…" (native save dialog,
  Downloads by default). Saved copies are ordinary files outside the app's
  encryption; the How it works screen says so.
- Offline: attachments wait on the sender's computer, exactly like texts, and
  transfer when both are online. An interrupted transfer resumes where it
  stopped.
- Texts, edits and reactions never wait behind a file transfer.

## Non-goals (this stage)

- GIF search/picker, link previews, emoji picker — the next stage.
- Drag files *out* of the window; editing or re-sending attachments; adding
  attachments to an existing message by editing.
- Video transcoding or compressing photos. Files are sent as they are.
- Voice, video calls, screen share.

## Anti-goals

- Anything that sends files through a server that stores them, or lets a
  third party see them. Relays only ever see encrypted traffic, as for texts.
- A big file freezing the chat, the UI, or the app's memory (100 MB must never
  be loaded into memory or the webview in one piece).
- A corrupted or tampered file shown as if it were fine.

## Constraints

- Tauri 2 + Svelte 5 app, Rust core in `crates/yakluu-core`, networking in
  `crates/yakluu-net` (iroh 1.6, n0 relays). Windows (WebView2) and macOS
  (WKWebView).
- The connection is already end-to-end encrypted (iroh QUIC/TLS 1.3, peer key
  pinned to the contact). Files use the same connection, so they get the same
  protection.
- The local database is SQLCipher-encrypted. **Files on disk must be encrypted
  too** (my call): otherwise photos would sit in plain view in the app folder
  while the texts next to them are locked.
- Protocol changes must not break an un-updated peer: an older app that gets a
  message with attachments still shows the caption (unknown fields are
  ignored), and the new file stream is a separate channel the old app never
  opens.
- Retention rules carry over from the main spec: a message's files are deleted
  with it (trim, delete); pinned messages keep theirs; a pin restore re-sends
  the message and the receiver re-fetches its files.
- Untrusted input: incoming file names, types and sizes are checked; file
  names are never used as paths; a peer can't make us write more than the size
  it announced, or more than 100 MB.
- Free: no paid services, no new servers.

## Approaches

1. **A separate file channel on the existing connection (chosen by the
   user).** The message carries a small description of each file (name, type,
   size, fingerprint, thumbnail). The receiver asks the sender for the file on
   its own stream inside the same encrypted connection, starting from the bytes
   it already has, and checks the fingerprint at the end. No new dependencies,
   same relay fallback as texts, texts never wait behind it. Cost: we write
   and test the transfer code ourselves.
2. **iroh-blobs.** Ready-made, resumable, verified. Rejected: pre-1.0, unclear
   fit with our iroh version, and a second storage system beside ours.
3. **Chunks as ordinary messages.** Simplest code, but a 100 MB video becomes
   ~100 queued events that clog texts. Rejected.

## Design (approach 1)

### Message format

`EventBody::Msg` gains `attachments: Vec<Attachment>` (serde default: empty).

```
Attachment {
  id: [u8; 16],          // random
  name: String,          // display only, ≤ 200 chars, sanitized
  mime: String,          // sniffed by the sender from content, not the name
  size: u64,             // ≤ 100 MB
  hash: [u8; 32],        // BLAKE3 of the whole file
  thumb: Option<bytes>,  // JPEG/WebP ≤ 48 KB, ≤ 320 px on the long side
  width, height: Option<u32>, duration_ms: Option<u32>,
}
```

A message may have empty text if it has attachments. With 10 thumbnails the
event stays well under the 1 MB frame limit.

### Transfer

- New ALPN `yakluu/files/1`, accepted only from known contacts (same check as
  chat). A QUIC connection carries one ALPN, so files get their own
  connection (same endpoint, same relay fallback); the accept loop routes
  incoming connections by ALPN. The side with something to fetch dials.
- The **receiver pulls**: `Get { attachment_id, offset }` → the sender replies
  with the bytes from `offset` to the end in raw chunks, or `NotFound`. The
  receiver writes as it goes, and at the end checks size and BLAKE3; on a
  mismatch it deletes the partial file and retries from 0 once, then marks the
  attachment failed (with a Retry action).
- The receiver only fetches attachments of messages it holds, from the contact
  that sent them, and only the announced size.
- Fetch order: oldest message first, one file at a time per contact (keeps it
  simple and leaves room for texts). Fetching starts automatically when the
  message arrives and resumes on reconnect and app restart.
- The sender serves an attachment for as long as it still has the message;
  delete or trim stops it (`NotFound`).
- Progress events go to the UI at most ~5 times a second, for both the sender
  (bytes served) and the receiver (bytes stored).

### Storage

- Files live in `<app data>/media/`, each encrypted with
  XChaCha20-Poly1305 in fixed 64 KB chunks (chunk index in the nonce) under a
  key derived from the database key. Chunked so playback can seek and
  resume can append without rewriting.
- A `attachments` table in the database: id, message id, contact, meta json,
  state (`local` | `fetching` | `done` | `failed`), bytes stored.
- Deleting or trimming a message deletes its files in the same step.
- Startup deletes orphaned files (no database row). A partial file with a
  `fetching` row is kept and resumed, never treated as stale.
- The database gets its first schema migration (`user_version` 1 → 2), which
  adds the table; existing data is untouched.
- Settings shows how much space media uses for each chat.

### Showing media in the webview

- A custom Tauri URI scheme `yakluu-media://<attachment id>` streams the
  decrypted file, with HTTP Range support so `<video>` can seek and only the
  needed part is decrypted. Thumbnails can be inline data URLs. CSP adds the
  scheme to `img-src` and `media-src`. Nothing else in the app gets file
  access.
- Only the original sender's MIME type list decides how it's shown:
  `image/png|jpeg|gif|webp` → image, `video/mp4|webm|quicktime` → video (with a
  fallback to a file card if the webview fails to play it), everything else →
  file card. SVG and HTML are always file cards (never rendered).

### Sending

- The composer shows picked files as removable chips with thumbnails before
  sending. Picking uses the native file dialog (Tauri dialog plugin); drag-drop
  and paste go through the webview. Tauri's own file-drop handling must not
  swallow drops before the webview sees them (turn it off for the window, or
  use its drop event instead).
- The sender's app copies (encrypting) each file into `media/` before the
  message is queued, so later changes to the original don't matter and the
  original can be deleted. It also sniffs the MIME type and makes the thumbnail
  (images: Rust `image` crate; videos: the webview grabs a frame from a
  `<video>` element and hands it back).
- Files over 100 MB, or more than 10, are refused in the composer with a clear
  message before anything is copied.

### Pin restore

- When a pinned message is re-sent during sync (main spec's convergence rule),
  its attachment descriptions go with it, and the receiver fetches the files
  from the sender as usual.

### Pins panel

- New store query and command: all pinned messages for a contact, newest pin
  first, independent of what's loaded.
- "Jump to" loads history around the message (new command: messages around an
  id) instead of paging from the bottom repeatedly.

### Notifications and previews

- Sidebar preview for a message without a caption: "📷 Photo", "🎬 Video",
  "📎 File name.pdf" (with a count if several).
- **Notifications are unchanged** (my call): they keep saying only "New message
  from X", per the main spec's privacy rule and the existing
  `notification_never_has_message_text` test. File names are content and must
  not land in the OS notification history.

## Left to the builder

- Exact wire encoding of `Get`/chunks (length-prefixed like chat frames is
  fine), chunk size on the wire, timeouts.
- How the custom scheme is registered (`register_asynchronous_uri_scheme_protocol`).
- Which Rust crates for MIME sniffing (`infer`), BLAKE3 (`blake3`), images
  (`image`, no codecs beyond PNG/JPEG/GIF/WebP), AEAD (`chacha20poly1305`).
- Thumbnail sizing details and the viewer's look, within the existing style.
- Test strategy: core transfer tests with two in-process nodes (like the
  existing sync tests), including interrupted-and-resumed and tampered-file
  cases; UI tests with the mock backend.

## Open questions for the user

- None blocking. See the builder-check notes once reviewed.

## Update (2026-12-10, after the phone stage)

Approved in chat: photos and videos work on the phones in this stage too.
The pins-panel half of this document already shipped; what follows is media.

### Phones

- The phone web app can **send** photos and videos from the camera roll
  (the 📎 button opens the iOS picker) and **show** them in the chat: photos
  inline, videos playable, files as cards with Save.
- The phone talks only to its own computer (as for texts). Sending: the
  phone uploads the file to its computer in pieces over the remote link
  (`upload_begin` / `upload_chunk` / `upload_finish`), then asks it to send the
  message. Showing: the phone fetches thumbnails and files from its computer
  in pieces (`media_read`) and plays them from memory (a blob). Progress shows
  in both directions.
- The remote allowlist grows by exactly those commands; a phone can only read
  attachments of chats on its computer, and an upload is capped at 100 MB and
  10 per message like the desktop.

### File formats (the user chose "convert", option 3)

iPhones record HEIC photos and HEVC (.mov) videos, which her Windows computer
can't show. So:
- Picking from an iPhone's camera roll in the phone app: iOS itself hands the
  page a JPEG and (usually) an H.264 video — nothing to do.
- Sending from the **Mac** app: HEIC/HEIF photos are converted to JPEG with
  macOS's built-in `sips`, and HEVC videos to H.264 MP4 with the built-in
  `avconvert`, before sending. Free, no new dependencies. If conversion fails,
  the original is sent.
- Anything the receiving screen still can't show or play falls back to a file
  card with Save (never a broken player).

### Changes to the original design (builder's calls)

- **No new table or migration:** attachment descriptions and their state live
  in the message's JSON (the database already stores messages as JSON). The
  bytes-received count is the encrypted partial file's length.
- **Thumbnails are not in message lists** (they'd overflow phone frames):
  messages carry `has_thumb`; the thumbnail is fetched like a file.
- **Thumbnails ≤ 32 KB** (10 per message must fit one 1 MB frame with room).
- **Transfer:** the new `yakluu/files/1` protocol uses the side-route
  mechanism added for phones (only contacts get in).
