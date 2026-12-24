# The vault: design (2026-12-24)

**Intent.** Someone I work with drops their files into the app and they land on my
computer, encrypted, sorted and ready to open. No Google Drive, no links, no
"can you give me access". The user left the shape open ("surprise me").

## What people get
- A **Vault** button in the sidebar opens one page with everyone's files: newest first,
  search, and a filter per person. The same page opens from a chat, already filtered.
- **Drop files or whole folders** on it (or Add files). Files up to 2 GB. Pick the
  person when there's more than one; add a folder name and a short note if you like.
- **They arrive by themselves.** As soon as both computers are on, files copy over in
  the background, resume after a cut connection, and are checked at the end. After
  that the other computer can be off: the file is on both.
- **Versions.** Adding `map.rbxl` again to the same folder doesn't make "map (2)". It
  becomes the newest version, and the older ones stay one click away.
- **Folders** keep their structure, and "Save folder" puts it back on disk as it was.
- Each file shows who added it, when, its size, and *Waiting for Sofía*, *Sending 40%*
  or *Delivered*. New ones carry a dot until the page is opened.
- The chat gets a line, "Sofía added 3 files to the vault", which counts as unread and
  notifies like a message does. Notifications never name files.
- Deleting mine takes it off my computer and stops sending it. **It never deletes the
  copy the other person already has**; theirs is then marked "removed by Sofía".
  Deleting one of theirs only removes my copy.

## Non-goals
Opening or adding from a phone, editing files in the app, a vault shared by a whole
group (comes with group chats), links for people without the app.

## What it can't do, and says so
There's no server, so a file travels only while both computers are on with YaKluu
running. Until then it shows "Waiting for Sofía's computer". Vault files are extra
copies: adding a 1 GB file uses 1 GB here and 1 GB there. The page shows the total.

## How it works
- **Each side owns the items it added.** Item: id, folder, name, size, BLAKE3 hash, time,
  note. At most 1000 per person and contact. Folder: up to 8 parts, 200 bytes.
- **List sync, like custom emoji.** At each session start and after each change a computer
  sends its whole list for that contact (frame `Vault`). The receiver stores what's new,
  marks what's gone, and reports what it has in full (frame `VaultHave`), which is what
  "Delivered" means. Older apps skip both frames and catch up after updating.
- **Bytes** go over the existing file protocol (`yakluu/files/1`) with a new request,
  `GetVault { item, offset }`: same resuming, pacing and hash check as attachments. An
  item is served only to the contact it was added for. Vault
  files travel on their own connection, so a big one doesn't hold up photos in the chat.
- **Storage:** a second encrypted media folder, `vault`, limit 2 GB per file. Nothing is
  written unencrypted until Save or Open.
- **Limits on what arrives by itself:** files up to 500 MB, while that person's files here
  total under 10 GB and at least 5 GB of disk stays free. Anything else shows a Download
  button.
- **Names from the other side are never trusted as paths.** No `..`, absolute paths, drive
  letters, separators, control characters or Windows device names, checked on arrival and
  again when saving. Saving never overwrites: it adds a number.
- **Open** saves to Downloads and shows the file there. The app never runs a received file.

## Approaches
1. *Owned lists compared at each connection, bytes pulled by the receiver* (chosen): heals
   itself, tolerates old versions, and reuses the emoji sync and the file transfer.
2. A vault as a chat with attachments: least code, but the 100 MB and message-count limits
   apply, old messages are trimmed with their files, and there are no versions.
3. A truly shared folder both can edit: needs conflict handling, and one person's delete
   would destroy the other's copy.

## Order of work
1. Core: items, storage, list sync. 2. Core: transfer, limits, delivered. 3. App commands:
add files and folders, save, open, remove. 4. The page, chat line, unread dot. 5. Docs,
review, merge.
