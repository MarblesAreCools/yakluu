# Pins panel — short design

**Why:** like Discord, see every pinned message in a chat, not just the newest.
Today the bar under the header shows only the newest pin among the messages
already loaded, so older pins are invisible.

**Approved by the user** (no objection to the sketch; "yes do 2" accepted the
order "pins panel first").

**Approaches:** (1) a backend query for all pins of a chat, kept in app state
and updated live from pin events (chosen); (2) derive pins from loaded
messages (current behaviour, misses older pins — rejected).

**Design:**
- 📌 button in the chat header with the pin count; opens a panel under the
  header (role dialog, "Pinned messages"), newest pin first, loaded from a new
  `pinned(contact)` command that reads every pinned message, however old.
- Each row: avatar/name, time, text, **Unpin**. Clicking the row closes the
  panel, loads older history until the message is on screen, scrolls to it and
  flashes it.
- The pinned bar stays, shows the newest pin from the full list, and opens the
  panel when clicked.
- Esc or clicking outside closes the panel; empty state explains how to pin.
- Pin/unpin from anywhere (menu, panel, the other person) updates the list and
  count live.

**Non-goals:** search in pins, pin limits, reordering.
