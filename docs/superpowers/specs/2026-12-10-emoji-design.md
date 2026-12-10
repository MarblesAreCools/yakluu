# Emoji picker — design (2026-12-10)

Approved in chat ("go ahead") after this was laid out:

**Intent.** Every standard emoji, in messages and in reactions, without leaving the
app or touching the internet. Today the only emoji UI is six quick reactions.

**Goals**
- A 😊 button beside the message box opens a picker with every standard emoji
  (Unicode Emoji 17.0, ~1900 base emoji): category tabs, search by name, a
  "Recently used" row, and a skin-tone choice that is remembered.
- Picking inserts the emoji at the cursor in the message box; the picker stays
  open so several can be added (Esc or clicking away closes it).
- Reactions use the same picker: the 😊 beside a message and a "+" after the
  quick reactions in the message menu open it; picking reacts and closes it.
- Works on the desktop and in the phone web app (touch, small screen).

**Non-goals / anti-goals**
- No GIFs, stickers or custom emoji (later stage).
- Nothing fetched at run time; no emoji images bundled. Emoji use each
  device's own emoji font (Apple on Mac/iPhone, Microsoft on Windows).
  Known and accepted: Windows shows country flags as two letters ("ES").
- No change to the chat protocol.

**Constraints**
- The emoji list ships in the app: `unicode-emoji-json` (MIT) data, trimmed at
  build time to what the picker needs.
- A reaction must fit the existing 32-byte limit (`MAX_EMOJI`, enforced by the
  partner's app too): emoji longer than that aren't offered as reactions.
- Emoji the device can't draw (newer than its emoji font) are hidden, so nobody
  picks a blank box; detection is by drawing a sample of each emoji version.
- Recently used (max 24) and the skin tone live in localStorage.

**Approaches considered**
1. *System emoji font + bundled name list* (chosen): small, private, looks
   native on each device; flags on Windows are letters.
2. Bundled image set (Twemoji-style) everywhere: identical look and flags on
   Windows, but several MB bigger and emoji in text would need image swapping.
3. OS emoji panel (Win+. / Ctrl+Cmd+Space): no work, but no reactions, no
   iPhone web support, inconsistent.

**Left to the builder:** layout details, keyboard navigation inside the grid,
the exact sample emoji per version for detection.
