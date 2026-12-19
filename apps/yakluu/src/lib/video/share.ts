// Sharing a screen (a display or one window) or the camera: capture, encode,
// and hand each encoded frame to the core, which sends it to the call.
import { api, errText, type VideoSent } from "../api";
import type { ScreenQuality, VideoKind } from "../types";
import { Bitrate, encoderConfig, fit, pickCodec, preset, type Preset } from "./codec";

export const SCREEN_REFUSED =
  "YaKluu isn't allowed to record the screen. In System Settings → Privacy & Security → Screen & System Audio Recording, switch YaKluu on, then quit and reopen YaKluu.";
/** The Mac refused though screen recording is switched on for YaKluu. */
export const SCREEN_BLOCKED = "This Mac didn't let YaKluu share the screen. Try again, or share a single window instead.";
const CANT_ENCODE = "This computer can't send video.";
const ENCODER_FAILED = "Video stopped: the encoder failed.";

/** A refusal this quick came from the system, not from a person closing the picker. */
const QUICK_REFUSAL_MS = 1000;
/** A keyframe at least this often, so a lost frame heals by itself. */
const KEY_EVERY_MS = 2000;
/** Keyframes asked for (by drops or the other side) at most this often. */
const KEY_GAP_MS = 500;
/** Frames on their way to the core before deltas are skipped. */
const MAX_PENDING = 3;
/** Frames waiting in the encoder before new ones are skipped. */
const MAX_ENCODING = 2;
/** Bytes before the payload: [1 kind][1 key][8 ts_us LE]. */
const HEAD = 10;

/** Why sharing couldn't start, in words for the call bar. */
export class ShareError extends Error {}

export interface ShareOpts {
  quality: ScreenQuality;
  relay: boolean;
  os: string;
  /** Sharing stopped by itself (the window closed, the system's "Stop sharing", the call ended). */
  onEnded: () => void;
  /** Sharing stopped because something broke. */
  onError: (text: string) => void;
}

export interface Share {
  stream: MediaStream;
  stop(): void;
  setRelay(on: boolean): void;
  /** The other side lost frames: make the next one a keyframe. */
  keyframe(): void;
}

function cameraError(name: string, os: string): string {
  switch (name) {
    case "NotAllowedError":
      return os === "macos"
        ? "YaKluu isn't allowed to use the camera. In System Settings → Privacy & Security → Camera, switch YaKluu on."
        : "YaKluu isn't allowed to use the camera. In Settings → Privacy & security → Camera, let apps use the camera.";
    case "NotFoundError":
    case "OverconstrainedError":
      return "No camera found.";
    case "NotReadableError":
      return "The camera is in use by another app.";
    default:
      return "The camera didn't start.";
  }
}

async function capture(kind: VideoKind, p: Preset, os: string): Promise<MediaStream | null> {
  const started = performance.now();
  try {
    if (kind === "screen")
      return await navigator.mediaDevices.getDisplayMedia({
        video: { width: { max: p.width }, height: { max: p.height }, frameRate: { ideal: p.fps, max: p.fps } },
        audio: false,
      });
    return await navigator.mediaDevices.getUserMedia({
      video: { width: { ideal: p.width }, height: { ideal: p.height }, frameRate: { ideal: p.fps } },
      audio: false,
    });
  } catch (e) {
    const name = e instanceof DOMException ? e.name : "";
    if (kind === "camera") throw new ShareError(cameraError(name, os));
    if (name === "NotAllowedError" && os === "macos" && performance.now() - started < QUICK_REFUSAL_MS) {
      // Only send them to System Settings if the setting really is off.
      const allowed = await api.screenCaptureAllowed().catch(() => null);
      throw new ShareError(allowed === true ? SCREEN_BLOCKED : SCREEN_REFUSED);
    }
    // The person closed the picker.
    if (name === "NotAllowedError" || name === "AbortError") return null;
    throw new ShareError("The screen couldn't be shared.");
  }
}

/** Calls `onFrame` with each new frame of `track` until the returned function is called. */
function frames(track: MediaStreamTrack, fps: number, onFrame: (f: VideoFrame) => void): () => void {
  const Processor = (globalThis as any).MediaStreamTrackProcessor;
  if (Processor) {
    const reader: ReadableStreamDefaultReader<VideoFrame> = new Processor({ track }).readable.getReader();
    let done = false;
    (async () => {
      while (!done) {
        const r = await reader.read();
        if (r.done) break;
        if (done) r.value.close();
        else onFrame(r.value);
      }
    })().catch(() => {});
    return () => {
      done = true;
      reader.cancel().catch(() => {});
    };
  }
  // WebKit: draw the track into a video element and take frames from it.
  const v = document.createElement("video");
  v.muted = true;
  v.playsInline = true;
  v.srcObject = new MediaStream([track]);
  v.play().catch(() => {});
  let done = false;
  let last = -1;
  const grab = () => {
    if (done || v.readyState < 2 || !v.videoWidth || v.currentTime === last) return;
    last = v.currentTime;
    try {
      onFrame(new VideoFrame(v, { timestamp: Math.round(performance.now() * 1000) }));
    } catch {
      // No frame yet.
    }
  };
  const onVideoFrame = () => {
    grab();
    if (!done) v.requestVideoFrameCallback(onVideoFrame);
  };
  if ("requestVideoFrameCallback" in v) v.requestVideoFrameCallback(onVideoFrame);
  // Also on a timer, in case frame callbacks pause while the window is hidden.
  const timer = setInterval(grab, 1000 / fps);
  return () => {
    done = true;
    clearInterval(timer);
    v.srcObject = null;
  };
}

/** Starts sharing; null if the person cancelled the picker. Throws ShareError with words for the call bar. */
export async function startShare(kind: VideoKind, opts: ShareOpts): Promise<Share | null> {
  let p = preset(kind, opts.quality, opts.relay);
  const stream = await capture(kind, p, opts.os);
  if (!stream) return null;
  const track = stream.getVideoTracks()[0];
  const endAll = () => stream.getTracks().forEach((t) => t.stop());
  if (kind === "screen" && p.fps >= 60) track.contentHint = "motion";
  const got = track.getSettings();
  let [w, h] = fit(got.width ?? p.width, got.height ?? p.height, p);
  const codec = await pickCodec(w, h, p.fps, p.bitrate);
  if (!codec) {
    endAll();
    throw new ShareError(CANT_ENCODE);
  }
  try {
    await api.videoSet(kind, codec);
  } catch (e) {
    endAll();
    throw new ShareError(errText(e));
  }

  let stopped = false;
  let needKey = true;
  /** A frame went missing on its way: deltas can't be decoded until a keyframe. */
  let broken = false;
  let lastKey = -Infinity;
  let lastFrame = -Infinity;
  let pending = 0;
  let queue: Promise<unknown> = Promise.resolve();
  const rate = new Bitrate(p.bitrate, performance.now());
  let scaler: OffscreenCanvas | null = null;

  const encoder = new VideoEncoder({
    output: (chunk) => send(chunk),
    error: () => {
      if (stopped) return;
      stop();
      opts.onError(ENCODER_FAILED);
    },
  });
  const configure = () => {
    if (encoder.state !== "closed") encoder.configure(encoderConfig(codec, w, h, p.fps, rate.current));
  };
  configure();

  function send(chunk: EncodedVideoChunk) {
    if (stopped) return;
    const key = chunk.type === "key";
    if (key) broken = false;
    else if (broken) return;
    if (pending >= MAX_PENDING && !key) {
      result("dropped");
      return;
    }
    const buf = new Uint8Array(HEAD + chunk.byteLength);
    buf[0] = kind === "screen" ? 0 : 1;
    buf[1] = key ? 1 : 0;
    new DataView(buf.buffer).setBigUint64(2, BigInt(Math.max(0, Math.round(chunk.timestamp))), true);
    chunk.copyTo(buf.subarray(HEAD));
    pending++;
    // One at a time, so frames reach the core in order.
    queue = queue
      .then(() => api.videoSend(buf))
      .then(
        (r) => {
          pending--;
          result(r);
        },
        () => {
          pending--;
          broken = true;
          needKey = true;
        },
      );
  }

  function result(r: VideoSent) {
    if (stopped) return;
    const now = performance.now();
    if (r === "off") {
      stop();
      opts.onEnded();
    } else if (r === "dropped") {
      // Later deltas can't be decoded on the other side until a keyframe.
      broken = true;
      needKey = true;
      if (rate.drop(now) !== null) configure();
    } else if (r === "paused") {
      // Reconnecting: not the link being slow, so the bitrate stays.
      broken = true;
      needKey = true;
    } else if (rate.clean(now) !== null) configure();
  }

  const stopFrames = frames(track, p.fps, (frame) => {
    const now = performance.now();
    if (stopped || now - lastFrame < 1000 / p.fps - 4 || encoder.encodeQueueSize > MAX_ENCODING) {
      frame.close();
      return;
    }
    lastFrame = now;
    const [fw, fh] = fit(frame.displayWidth, frame.displayHeight, p);
    if (fw !== w || fh !== h) {
      // The shared window changed size.
      [w, h] = [fw, fh];
      configure();
      needKey = true;
    }
    let input = frame;
    if (frame.displayWidth !== w || frame.displayHeight !== h) {
      scaler ??= new OffscreenCanvas(w, h);
      if (scaler.width !== w || scaler.height !== h) [scaler.width, scaler.height] = [w, h];
      scaler.getContext("2d")!.drawImage(frame, 0, 0, w, h);
      input = new VideoFrame(scaler, { timestamp: frame.timestamp });
      frame.close();
    }
    const keyFrame = (needKey && now - lastKey >= KEY_GAP_MS) || now - lastKey >= KEY_EVERY_MS;
    if (keyFrame) {
      needKey = false;
      lastKey = now;
    }
    try {
      encoder.encode(input, { keyFrame });
    } catch {
      needKey = true;
    }
    input.close();
  });

  function stop() {
    if (stopped) return;
    stopped = true;
    stopFrames();
    endAll();
    if (encoder.state !== "closed") encoder.close();
    api.videoSet(kind, null).catch(() => {});
  }

  track.addEventListener("ended", () => {
    if (stopped) return;
    stop();
    opts.onEnded();
  });

  return {
    stream,
    stop,
    setRelay(on: boolean) {
      if (stopped) return;
      p = preset(kind, opts.quality, on);
      rate.reset(p.bitrate, performance.now());
      track.applyConstraints({ width: { max: p.width }, height: { max: p.height }, frameRate: { max: p.fps } }).catch(() => {});
      [w, h] = fit(w, h, p);
      configure();
      needKey = true;
    },
    keyframe() {
      needKey = true;
    },
  };
}
