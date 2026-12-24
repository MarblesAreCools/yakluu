# Live folders: design (2026-12-24)

**Intent.** Link a folder on my computer to the vault. What I put in it, change or take
out is there for the other person by itself. "Link ur folder, share permission, and syncs
so live edits are automatically in there for the other person to grab." The rest was left
open ("surprise me").

## What people get
- **Link a folder** in the vault: pick a folder, who gets it, and for each person
  *Can view* (they take files) or *Can edit* (their changes come back too). It can be
  changed or stopped at any time.
- The other side sees a **live folder** in their vault, with every file, always the newest
  version. They can save single files as before, or **Keep on this computer**: a new
  folder, where they choose, that follows mine.
- A saved file is on the other computer seconds later, if both are on. Else when they
  next are: only the newest version goes.
- **Both changed the same file:** both stay. The folder's owner keeps the name; the other
  version becomes `map (Pablo's copy).rbxl`, on both computers.
- **One changed it, one deleted it:** the change wins.
- A file the other person deleted goes to the Trash / Recycle Bin, never straight away.
  Replaced versions stay in the vault, the last 3.
- The chat says "Sofía shared the folder Lobby with you" (counts as unread, notifies like
  the vault does). Saves after that are silent.

## Never shared, never accepted
Anything starting with a dot (`.env`, `.git`, `.ssh`), `node_modules`, half-written and
lock files. The same rule holds for what comes in, so nobody can plant a `.git/hooks`.
Links aren't followed, in or out. Files over 2 GB, or with names Windows can't keep, stay
behind and are counted on the folder's card. The home folder, a whole disk and YaKluu's
own folder can't be linked.

## How
- **Bytes are vault items** (`VaultItem.live` says which folder), so transfer, resume,
  checks, limits and encryption are the vault's. A person's vault holds 1000 items, so a
  live folder has at most that many files.
- Two new frames, skipped by versions that don't know them: `Live` (folders I share with
  you) and `LiveFiles` (what I have in one: path, hash, item, and which edits led to it).
  Each side sends its whole list when it changes.
- **Edits are counted per side**, so every version says which of the owner's and which of
  the other's edits it includes. Theirs includes all of mine: take it. Mine includes all
  of theirs: nothing to do. Neither: both changed it. The owner waits while the
  other settles it (a deletion loses, else both are kept), and settling is an edit too.
  (Two simpler rules failed a simulation: comparing contents alone, and letting both
  sides settle, each left the two folders different for good after some orders of edits.)
- The folder is looked at every 2 seconds (no file watcher: works the same on every disk).
  A file counts once it's the same in two looks, so half-copied files don't travel; it
  counts as deleted once it's missing twice.
- **A folder that can't be read is never taken for an empty one**: missing (unplugged,
  moved), unreadable or too big means nothing is sent and nothing is deleted.
- Writing: to a hidden part file in the same folder, then renamed over, only if what's
  there is still what was last looked at.
- **Someone who may only look counts no edits**: nobody hears of them. What's remembered
  is the owner's version theirs is based on, and that it has something of their own. A new
  version makes one copy of theirs, not one per save.
- **From view to edit, nothing goes by itself**: what they did before that was in a
  private copy. The card asks; until then they're still a viewer. Files they deleted
  aren't deleted for the owner, but come back.
- **Names**: a Mac or Windows disk also opens a folder with other capitals, and Windows
  with a short name (`GIT~1` is `.git`). So short names are refused, and a folder that's
  there under another spelling is renamed to the one they use, or left alone if it's
  hidden. CI tries this on both.
- When the owner stops sharing, a kept folder stays on its card, saying so.
- The owner checks permission: lists from someone who may only view are dropped.

## Not in this version
Groups, phones (they see the chat line), empty folders, renaming a live folder.
