# Custom emoji — design (2026-12-24)

The last piece of the original design (`2026-12-08-private-chat-design.md`, "Custom
emoji"). **Intent.** Both people add their own pictures as emoji and use each
other's, in messages and reactions, like on Discord, without a server.

## What people get
- Settings → Emoji (computers): add PNG, JPEG, GIF or WebP files, rename, delete.
  Animated ones stay animated. At most 200 each.
- The emoji picker shows "Your emoji" and "Sofía's emoji" above the standard ones,
  for messages and for reactions, on computers and on phones. Search finds them.
- Picking one writes `:name:` in the message box. It shows as the picture once sent.
- Old messages keep their pictures after an emoji is renamed or deleted.

## Non-goals
Adding emoji from a phone, stickers, suggestions while typing `:na`, sharing one
contact's emoji with another contact.

## How it works
- **Pictures.** Still ones are shrunk to fit 128×128 and stored as PNG. Animated ones
  of at most 512 KB and 512×512 are kept as they are; bigger ones are shrunk to a
  128×128 GIF. The stored picture is at most 512 KB, and named by its BLAKE3 hash.
- **Names** are 2–28 of `a-z 0-9 _`, unique in one person's list. In a chat, mine go
  first; one of theirs with a name I also use is offered as `:name~2:`.
- **Messages** carry `emojis: [{name, hash}]` for the `:name:`s in their text, filled in
  by the sender's computer. Reactions are `:name:` plus the hash. An older version of
  the app shows the text `:name:`. At most 40 per message.
- **Sync** isn't through the outbox: an older app acknowledges and drops events it
  doesn't know, so emoji sent to it would be lost for good. Instead, at the start of
  each session and after each change, a computer sends its whole list (names and
  hashes). The other side stores it and asks for the pictures it lacks, one at a time,
  so messages get through in between. Older apps skip these frames.
- **Checks on arrival:** list at most 200, valid unique names; a picture must have been
  asked for, match its hash, be PNG, GIF or WebP, at most 512 KB and 512×512.
- **Storage:** in the encrypted database. A picture that no list and no message uses is
  deleted by the daily cleanup.
- **Phones** ask their computer for the list and the pictures; nothing else changes.

## Approaches
1. *List compared at each connection* (chosen): heals itself after updates, new
   contacts and lost data. Costs one small frame per connection.
2. Outbox events like profiles: less code, but lost if the other app is older.
3. Picture sent inside each message: no sync, but the other person couldn't use it,
   and every message would grow.
