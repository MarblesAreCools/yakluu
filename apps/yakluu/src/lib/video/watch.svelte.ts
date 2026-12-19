// The other person's screen and camera: frames from the core are decoded
// and drawn on a canvas per kind.
import type { Channel } from "@tauri-apps/api/core";
import { api } from "../api";
import type { VideoKind } from "../types";

/** Frames waiting in the decoder before deltas are skipped until a keyframe. */
const MAX_DECODING = 6;
const HEAD = 10;

interface Slot {
  codec: string | null;
  decoder: VideoDecoder | null;
  canvas: HTMLCanvasElement;
  needKey: boolean;
  /** Bumped on every codec change, so a slow support check can't win over a newer one. */
  gen: number;
}

export class Watch {
  /** This kind's codec can't be decoded here. */
  unsupported = $state<Record<VideoKind, boolean>>({ screen: false, camera: false });
  private slots: Record<VideoKind, Slot>;
  private channel: Promise<Channel<ArrayBuffer> | null>;
  private stopped = false;

  constructor(private onFrame?: (kind: VideoKind) => void) {
    const slot = (): Slot => ({ codec: null, decoder: null, canvas: document.createElement("canvas"), needKey: true, gen: 0 });
    this.slots = { screen: slot(), camera: slot() };
    this.channel = api.videoListen((buf) => this.frame(buf)).catch(() => null);
  }

  canvas(kind: VideoKind): HTMLCanvasElement {
    return this.slots[kind].canvas;
  }

  /** The other person started (codec) or stopped (null) sending this kind. */
  async setCodec(kind: VideoKind, codec: string | null) {
    const s = this.slots[kind];
    if (s.codec === codec || this.stopped) return;
    s.codec = codec;
    const gen = ++s.gen;
    this.close(s);
    this.unsupported[kind] = false;
    if (!codec) return;
    const config: VideoDecoderConfig = { codec, optimizeForLatency: true };
    let ok = false;
    try {
      ok = typeof VideoDecoder !== "undefined" && !!(await VideoDecoder.isConfigSupported(config)).supported;
    } catch {
      ok = false;
    }
    if (gen !== s.gen || this.stopped) return;
    if (!ok) {
      this.unsupported[kind] = true;
      return;
    }
    this.open(kind, config);
  }

  private open(kind: VideoKind, config: VideoDecoderConfig) {
    const s = this.slots[kind];
    const gen = s.gen;
    const decoder = new VideoDecoder({
      output: (f) => this.draw(kind, f),
      error: () => {
        // A broken frame: start again from the next keyframe.
        if (s.gen === gen && !this.stopped) this.open(kind, config);
      },
    });
    decoder.configure(config);
    s.decoder = decoder;
    s.needKey = true;
  }

  private close(s: Slot) {
    if (s.decoder && s.decoder.state !== "closed") s.decoder.close();
    s.decoder = null;
    const ctx = s.canvas.getContext("2d");
    ctx?.clearRect(0, 0, s.canvas.width, s.canvas.height);
  }

  private frame(buf: ArrayBuffer) {
    const b = new Uint8Array(buf);
    if (b.length <= HEAD || b[0] > 1) return;
    const s = this.slots[b[0] === 0 ? "screen" : "camera"];
    const key = b[1] === 1;
    const d = s.decoder;
    if (!d || d.state !== "configured") return;
    if (!key && (s.needKey || d.decodeQueueSize > MAX_DECODING)) {
      s.needKey = true;
      return;
    }
    s.needKey = false;
    const timestamp = Number(new DataView(buf).getBigUint64(2, true));
    try {
      d.decode(new EncodedVideoChunk({ type: key ? "key" : "delta", timestamp, data: b.subarray(HEAD) }));
    } catch {
      s.needKey = true;
    }
  }

  private draw(kind: VideoKind, f: VideoFrame) {
    const c = this.slots[kind].canvas;
    if (c.width !== f.displayWidth || c.height !== f.displayHeight) {
      c.width = f.displayWidth;
      c.height = f.displayHeight;
    }
    c.getContext("2d")?.drawImage(f, 0, 0);
    f.close();
    this.onFrame?.(kind);
  }

  stop() {
    this.stopped = true;
    this.close(this.slots.screen);
    this.close(this.slots.camera);
    this.channel.then((c) => {
      if (c) c.onmessage = () => {};
    });
  }
}
