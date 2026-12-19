# Screen share and camera in calls — design

## Why

The two of you want to show each other what's on screen while you talk (a game,
a video, a website), and see each other on camera. This finishes the call stage
from the main design (`2026-12-08-private-chat-design.md`, "Camera" and "Screen
share"). It ships in 0.3.0 together with voice calls.

## Goals (from the user)

- Share **a whole display or a single window**, not only one app.
- Camera video, FaceTime-style.
- Works between the Mac and the Windows PC, direct or through the relay.

## Non-goals

- Sound from the shared screen or app (system audio). Voice still goes through
  the call as before.
- Phones: they don't send or show video.
- Recording, remote control, drawing on the shared screen.
- More than one stream of each kind per person (one screen + one camera each).

## Anti-goals

- Video must never make the voice stutter or the chat stop.
- Nothing is sent outside the encrypted iroh connection. No new servers or
  services, and nothing paid.
- No raw frames over the app's IPC (1080p60 raw is ~500 MB/s).

## Approaches considered

1. **Native capture and encoding in Rust** (ScreenCaptureKit / Windows Graphics
   Capture, VideoToolbox / Media Foundation). Full control, our own picker, but
   four platform APIs that can't be built or run in this repo's test setup, so
   every bug would be found by the users.
2. **The webview captures and encodes** (`getDisplayMedia` / `getUserMedia`,
   WebCodecs `VideoEncoder` with hardware H.264), Rust only carries encoded
   frames over the call connection, and the other page decodes with
   `VideoDecoder`. The system's own picker offers displays and windows. All of it
   runs in the test browser here. Risk: the Mac webview's screen picker may be
   limited on some macOS versions.
3. libwebrtc. Large native dependency, its own transport and congestion control
   that would need tunnelling through iroh.

**Chosen: 2** (builder's call; the user said "dive in"). It's the only one that
can be tested end to end here, and both webviews ship hardware H.264. If the Mac
picker turns out to offer only whole displays, native capture for the Mac only
is the follow-up (approach 1, for one platform).

## How it works (decided)

- **Buttons in the call bar:** 🖥️ **Share screen** / **Stop sharing**, and
  📷 **Camera** / **Camera off**. Only while the call is on (not while ringing).
- **Picking:** Share screen opens the system's picker (displays and windows).
  Cancelling does nothing. If the Mac refuses screen recording: "YaKluu isn't
  allowed to record the screen. In System Settings → Privacy & Security →
  Screen & System Audio Recording, switch YaKluu on, then quit and reopen
  YaKluu." Closing the shared window, or the system's own "Stop sharing", stops
  the share.
- **Watching:** while either of you shares, the chat shows a video area under
  the call bar: their screen big, their camera as a tile, your own camera as a
  small mirrored preview, and "You're sharing your screen" while you share.
  **⛶ Full screen** (or double-click) fills the window's screen; Esc leaves.
- **Quality:** Settings → Voice gets **Screen share quality**: **1080p60**
  (default) or **720p30**. On the relay, screen share is capped at 720p30 and
  camera at 480p30. The bitrate drops when frames back up and climbs back slowly.
  Camera is 720p30.
- **Ending:** hanging up, or the call ending any way, stops both. A reconnect
  keeps sharing going (frames resume after a fresh keyframe).

## Transport (builder's calls)

- On the existing `yakluu/call/1` connection. Control frames gain
  `Video{call, kind, codec}` (codec `null` = stopped) and `Keyframe{call, kind}`.
- Each encoded frame goes on **its own unidirectional QUIC stream** with a small
  header (version, call id, kind, key flag, sequence, timestamp). A frame is at
  most 4 MiB.
- The sender keeps at most 3 frames in flight per kind. Beyond that, delta
  frames are dropped and the page is told (so it lowers the bitrate). A keyframe
  always goes, and cancels older unfinished frames of that kind.
- The receiver delivers frames in order. A gap that isn't healed within 100 ms
  (or by a keyframe) drops frames until the next keyframe and asks the sender for
  one (at most every 500 ms). The sender also makes a keyframe every 2 s.
- Codec: H.264 (Annex B, so keyframes carry their own parameters) when the
  encoder has it, else VP9, else VP8; announced in `Video`. The receiver says
  "This video can't be played here." if its decoder can't.

## Testing

- Rust: header round trip and limits, the in-order delivery rules, the send
  backlog rules, frames and keyframe requests between two engines, and video
  state cleared when the call ends.
- Playwright (Chromium's fake screen and camera, real WebCodecs): sharing sends
  encoded frames and announces the codec; frames coming back are decoded and
  drawn; cancel, stop, end-of-call, quality and relay caps, permission text,
  full screen.
- The users: share a display and a single window each way, and the camera, once
  on the direct path. Say whether the Mac picker offered windows.

## Left to the builder

Layout details, exact bitrates (starting points: 1080p60 6 Mbps, 720p30
2.5 Mbps, camera 1.5 Mbps, floor 300 kbps), and the wire header layout.
