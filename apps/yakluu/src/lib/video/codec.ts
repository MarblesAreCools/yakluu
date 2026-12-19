// Which codec, how big, how fast, and how many bits for shared video.
import type { ScreenQuality, VideoKind } from "../types";

/** Best first. H.264 goes as Annex B, so each keyframe carries its own parameters. */
export const CODECS = ["avc1.64002A", "avc1.4D002A", "avc1.42002A", "vp09.00.40.08", "vp8"];

export interface Preset {
  width: number;
  height: number;
  fps: number;
  bitrate: number;
}

const SCREEN: Record<ScreenQuality, Preset> = {
  "1080p60": { width: 1920, height: 1080, fps: 60, bitrate: 6_000_000 },
  "720p30": { width: 1280, height: 720, fps: 30, bitrate: 2_500_000 },
};
const CAMERA: Preset = { width: 1280, height: 720, fps: 30, bitrate: 1_500_000 };
const CAMERA_RELAY: Preset = { width: 640, height: 480, fps: 30, bitrate: 800_000 };

/** What to send: the chosen quality, capped on the relay. */
export function preset(kind: VideoKind, quality: ScreenQuality, relay: boolean): Preset {
  if (kind === "camera") return relay ? CAMERA_RELAY : CAMERA;
  return SCREEN[relay ? "720p30" : quality];
}

export function encoderConfig(codec: string, width: number, height: number, fps: number, bitrate: number): VideoEncoderConfig {
  const c: VideoEncoderConfig = {
    codec,
    width,
    height,
    framerate: fps,
    bitrate,
    bitrateMode: "variable",
    latencyMode: "realtime",
  };
  if (codec.startsWith("avc1")) c.avc = { format: "annexb" };
  return c;
}

/** The best codec this computer can encode at this size, or null if none. */
export async function pickCodec(width: number, height: number, fps: number, bitrate: number): Promise<string | null> {
  if (typeof VideoEncoder === "undefined") return null;
  for (const codec of CODECS) {
    try {
      const r = await VideoEncoder.isConfigSupported(encoderConfig(codec, width, height, fps, bitrate));
      if (r.supported) return codec;
    } catch {
      // Not this one.
    }
  }
  return null;
}

/** `w`×`h` shrunk (never grown) to fit `box`, in even numbers. */
export function fit(w: number, h: number, box: { width: number; height: number }): [number, number] {
  const s = Math.min(1, box.width / w, box.height / h);
  const even = (n: number) => Math.max(2, Math.floor((n * s) / 2) * 2);
  return [even(w), even(h)];
}

export const FLOOR = 300_000;
const DOWN = 0.7;
const UP = 1.15;
const DOWN_EVERY = 1000;
const CLEAN_FOR = 4000;

/** Bitrate that falls when the link drops frames and climbs back slowly. */
export class Bitrate {
  current: number;
  private lastDrop = -Infinity;
  private since: number;

  constructor(
    public max: number,
    now: number,
  ) {
    this.current = max;
    this.since = now;
  }

  /** A frame was dropped: the new bitrate, or null if unchanged. */
  drop(now: number): number | null {
    this.since = now;
    if (now - this.lastDrop < DOWN_EVERY) return null;
    this.lastDrop = now;
    const next = Math.max(FLOOR, Math.round(this.current * DOWN));
    return this.set(next);
  }

  /** A frame went: the new bitrate after a clean stretch, or null if unchanged. */
  clean(now: number): number | null {
    if (now - this.since < CLEAN_FOR || this.current >= this.max) return null;
    this.since = now;
    return this.set(Math.min(this.max, Math.round(this.current * UP)));
  }

  /** A new ceiling (quality or relay changed): starts there. */
  reset(max: number, now: number) {
    this.max = max;
    this.current = max;
    this.since = now;
  }

  private set(n: number): number | null {
    if (n === this.current) return null;
    this.current = n;
    return n;
  }
}
