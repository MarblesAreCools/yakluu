# Voice calls (computers) — design

Stage 3 of `2026-12-08-private-chat-design.md`, narrowed by the user on
2026-12-11: **computers first** (Mac and Windows); phones later, after the two
of them have heard how calls sound.

## Why

The two of them talk across the Atlantic (Mac in the USA, Windows PC in Spain)
and want to call each other inside their own private app, the way they would
on Discord, instead of on a service that isn't theirs. What makes it worth it:
it rings like Discord, it's private end to end, and it sounds good.

## Goals (from the user)

- Call from a chat. The other computer **rings with a ringtone** and shows a
  **Discord-like incoming-call popup with Accept and Decline**.
- In a call: **open mic** or **push-to-talk**, **Mute**, **Deafen**, and a
  **call timer** (main design).
- **Push-to-talk:** a key the user picks, working while another app (a game) is
  focused, and **passed through** to that app, not swallowed (main design).
- **Opus audio with echo cancellation and noise suppression**, end-to-end
  encrypted, no server that can listen (main design).
- Works on a direct connection **and** through the relay.

## Answers from the user (2026-12-16)

- **Games:** mainly **Roblox**. It doesn't run as administrator, and Discord's
  push-to-talk works with it, so global hooks are fine. The users test PTT with
  Roblox focused.
- **Mac permissions after updates:** no extra signing certificate; the user
  will re-allow after updates. So the app must **notice when a permission is
  gone** (mic denied, or Input Monitoring switched on but not working after an
  update) and say how to turn it back on (off and on again in System Settings),
  never fail silently.
- **Phones (my proposal, pending the user's OK):** while the computer rings,
  paired phones get "Incoming call from X", then "Missed call from X" if
  unanswered, through the existing Web Push; the missed-call line shows in the
  phone's chat too. Phones can't answer.

## Non-goals (this stage)

- Answering or making calls on the phone web app (decided: computers first;
  phones only get notified).
- Video and screen share (stage 4; the transport here should not block it).
- Group calls; calling while the other app is closed (calls need both apps
  open, main design).
- Call recording.

## Anti-goals

- Anything that lets a relay or third party hear a call.
- A ringtone or sound copied from another product: our own, generated or
  original.
- Push-to-talk that eats the key so the game never sees it.
- A call that silently has no sound: the UI must say when the mic is blocked,
  missing, or the other side can't be reached.
- Ringing that can't be stopped, or a popup that blocks the rest of the app
  forever.

## Constraints

- Tauri 2 app; desktop webviews are WKWebView (Mac) and WebView2 (Windows).
- iroh 1.6 link between the two computers, with QUIC datagrams available
  (`Connection::send_datagram`, `max_datagram_size`), direct or via relay.
  No TURN server exists.
- No paid services. Public repo. Ships through the in-app updater (0.3.0).
- Notifications never show content: "Incoming call from X" is the most.
- Mac: microphone needs `NSMicrophoneUsageDescription`; a global key listener
  needs the Input Monitoring permission.
- The builder can't hear audio: real-sound checks are done by the two users.

## Approaches considered

1. **Webview audio, Rust transport (chosen by the user).** The webview captures
   the mic with `getUserMedia` (echo cancellation, noise suppression and gain
   control on) and plays the other side through Web Audio, so its proven echo
   canceller sees what's played. Plain 48 kHz mono PCM in 20 ms frames goes
   between page and Rust over Tauri IPC (about 96 KB/s each way: small). Rust
   encodes/decodes Opus and sends it as QUIC datagrams on the iroh link, so it
   works direct and via relay.
2. **All-native audio in Rust** (device I/O plus a C++ echo-cancellation
   library). More native build work on two platforms and a weaker echo
   canceller to tune. Not chosen.
3. **The webview's own WebRTC calling.** Least code, but its packets can't go
   through the iroh relay and there's no TURN server, so calls fail on relay
   days. Ruled out.

## How calls work (decided)

### Starting, ringing, answering

- A **📞 Call** button in the chat header. Disabled with a reason when the other
  person is offline ("Sofía is offline") or a call is already on.
- Calls use their own protocol on the iroh link, `yakluu/call/1`: a control
  stream for the call's lifetime (Ring, Accept, Decline, Busy, End, Mute/Deafen
  state, PTT talking indicator) and datagrams for audio.
- **Caller** sees an outgoing-call bar ("Calling Sofía…" with Cancel) and hears
  a soft ringback tone. **Ringing stops after 30 s**: the caller sees "No
  answer", the callee gets a missed call.
- **Callee**: the app plays a **ringtone (ours, synthesized in the page)**, brings
  its window to the front (shows it from the tray if hidden), and shows the
  **incoming-call popup**: avatar, name, "Incoming call", **Accept** (green)
  and **Decline** (red). Also an OS notification "Incoming call from X". Esc or
  closing the popup doesn't decline; Decline does.
- **Both call each other at once**: the two attempts merge into one call (the
  one started by the lower key wins), instead of both seeing "busy".
- **Busy** (already in a call): the caller sees "Sofía is in another call" —
  with two people this only happens if a call didn't end cleanly; treat it as
  ending the stale call and ringing again.

### In a call

- A **call bar** at the top of the chat with the other person's avatar (with a
  ring that lights when they talk), the **timer**, the connection kind
  (Direct / RELAY badge, as in chat), and buttons **Mute**, **Deafen**,
  **Leave**. Deafen also mutes; un-deafen restores the mute state from before.
  The other side sees small mute/deafen icons on your avatar.
- Leaving the chat or closing the window doesn't end the call; the sidebar
  shows the call is on and clicking it returns to it. Quitting the app ends it.
- If the link drops, the call bar says "Reconnecting…" and keeps the call for
  up to 15 s; then it ends with "Call lost".

### Voice settings (Settings → Voice)

- **Input mode:** Open mic (default) or Push-to-talk.
- **Push-to-talk key:** "Press a key or mouse button…" to record; shows the
  key; works globally and passes through. On Mac, if Input Monitoring isn't
  granted, explains how to allow it and offers to open the right System
  Settings page.
- **Microphone** and **Speaker** pickers (where the webview allows choosing
  the output; otherwise the system default, said plainly).
- **Mic test:** a live level meter so you can see the mic works without
  calling.

### Call lines in the chat (builder's choice of storage)

- The chat shows small centered lines: "📞 Missed call from Sofía · 9:41 PM",
  "📞 Call · 23 min", "📞 No answer". Local to each computer, not synced, not
  counted in the 1000-message limit.
- A missed call also raises the chat's unread count and a notification
  "Missed call from X".

## Audio details (builder's calls, stated)

- Capture: `getUserMedia({ audio: { echoCancellation: true, noiseSuppression:
  true, autoGainControl: true, channelCount: 1 } })`, an AudioWorklet cuts
  20 ms frames at 48 kHz; frames go to Rust in batches over a Tauri channel.
- Opus in Rust (libopus): 48 kHz mono VOIP mode, ~32 kbit/s, in-band FEC on,
  DTX on so silence costs little; muted or PTT-released sends nothing.
- Datagram: call id, sequence number, timestamp, Opus payload; kept under
  `max_datagram_size` (it fits easily).
- Receive: adaptive jitter buffer (target ~60 ms, 40–200 ms range), Opus PLC
  and FEC for lost packets; decoded PCM back to the page for playback.
- The page plays through an AudioWorklet in the same AudioContext as capture,
  so the webview's echo canceller has the far-end reference.
- Push-to-talk: listen-only global hooks — macOS CGEventTap (listen-only),
  Windows low-level keyboard/mouse hooks that always call the next hook — in a
  small native module; keys and mouse side buttons.

## Risks the builder must retire early (spike first)

1. **Mic in the webview on both systems**: `getUserMedia` inside Tauri's
   WKWebView and WebView2 (permission prompts, Info.plist key, whether the
   prompt repeats). Ship a build with **Settings → Voice → Mic test** first and
   have the two users try it on their real computers before the rest.
2. **Hidden or minimized windows**: does the webview keep capturing and playing
   when hidden in the tray or minimized? If not, the window stays shown
   (minimizable) during a call.
3. **Echo cancellation with our own playback path**: confirm it cancels speaker
   echo on both systems (users' check with speakers, not headphones).
4. **Global key listening on macOS** from a background thread.

### If a spike fails (builder's call)

- The Opus, jitter-buffer and transport code takes and gives plain PCM frames,
  so it doesn't care where audio comes from. That keeps approach 2 (all-native
  audio) possible without redoing the network side.
- Echo cancellation not seeing our playback (risk 3): first try routing the
  far-end audio through a local WebRTC loopback (`RTCPeerConnection` pair inside
  the page) so the canceller treats it as call audio. If that fails too, stop
  and bring it back to the user: headphones-only, or approach 2.
- `getUserMedia` not working in one webview (risk 1): stop and bring it back to
  the user before building the rest.

### Releases and mixed versions (builder's call)

- The mic test ships first as **0.2.1**; calls ship as **0.3.0**.
- An app without calls refuses the `yakluu/call/1` protocol. The Call button
  then says "Sofía needs to update YaKluu" instead of failing silently.

## Testing

- Rust: two app cores on localhost run a call end to end with a synthetic
  tone: ring → accept → audio frames arrive and decode with high similarity
  to what was sent; loss and reordering cases through the jitter buffer;
  glare, busy, decline, timeout, drop-and-reconnect, end.
- UI (Playwright with the mock): call button states, popup, ringtone start and
  stop, call bar, mute/deafen/leave, settings, call lines.
- The users: mic test, then a real call each way, with speakers and with PTT
  while a game is focused.

## Left to the builder

Storage of call lines, exact control-message format, jitter-buffer tuning,
ringtone sound (original, synthesized), layout details within the sketches
above, and how the native PTT module is structured.
