# Quick fixes: type anywhere, message menu, unread badge

Short design, approved 2026-12-10. First of four pieces the user ordered:
quick fixes → voice calls → emoji/GIFs/link previews → video and screen share.

## Why
Using the first build, the user found it fiddly: you have to click the message
box before typing, and the small hover buttons for pin and delete are hard to
hit. They want it to feel like Discord, including the red unread number on the
app icon.

## What
- **Type anywhere (user's request):** with a chat open and no dialog up, typing a
  printable character anywhere focuses the message box and the character goes in.
  Shortcuts (Cmd/Ctrl/Alt combos), text selection and copy keep working. Dialogs
  keep their own typing.
- **Right-click menu on messages (user's request, Discord-style):** quick
  reactions row (👍 ❤️ 😂 😮 😢 🔥), Reply, Edit (own), Pin/Unpin, Copy text,
  Delete (own, red). Delete asks to confirm in a small dialog. The menu stays
  inside the window, closes on Escape, outside click, scroll or window blur, and
  works with the keyboard (arrow keys, Enter).
- **Hover toolbar (my call):** slimmed to react, reply and ⋯ (opens the same
  menu), with bigger hit targets.
- **No browser menu (my call):** right-click elsewhere shows nothing instead of
  the webview's Reload/Inspect menu; text boxes keep their copy/paste menu.
- **Unread badge (user's request):** the total unread count across chats on the
  Dock icon (macOS) and as an overlay on the taskbar button (Windows), "9+"
  above nine, hidden at zero. *My call:* the Windows overlay uses pre-rendered
  images (1–9, 9+), and it only shows while the taskbar button is visible.

## Approaches
- Menu: custom Svelte component (chosen) vs. Tauri's native menu API. Native
  menus can't show the emoji reaction row and look different on each OS.
- Badge: a Rust command called by the frontend when the unread total changes
  (chosen), so the platform differences stay in Rust and the UI tests can check
  the calls; vs. the JS window API, which has no Windows badge.

## Not in scope
Emoji picker, GIFs, link previews, calls (later pieces).
