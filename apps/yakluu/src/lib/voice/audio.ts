// The page's side of voice: the microphone in, sound out, both in one
// AudioContext so the webview's echo canceller hears what we play.
// Never inlined as a data: URL: the app's script-src only allows its own files.
import workletUrl from "./worklet.js?url&no-inline";

export const RATE = 48000;
export const FRAME = 960;

export const CAPTURE = {
  echoCancellation: true,
  noiseSuppression: true,
  autoGainControl: true,
  channelCount: 1,
};

/** Sound out only. */
export interface VoiceOut {
  /** The chosen speaker wasn't there, so the default one is used. */
  speakerMissing: boolean;
  /** Queues live call audio without waiting; at most 300 ms stays queued. */
  feed(pcm: Int16Array): void;
  close(): void;
}

export interface VoiceIo extends VoiceOut {
  /** The chosen microphone wasn't there, so the default one is used. */
  micMissing: boolean;
  onLevel(cb: (level: number) => void): void;
  /** Each 20 ms frame of the mic; returns a function that stops listening. */
  onFrame(cb: (f: Int16Array) => void): () => void;
  /** Called once if the mic goes away (unplugged) or this is closed. */
  onLost(cb: (reason: "disconnected" | "closed") => void): void;
  /** Plays a clip; resolves once it has finished. */
  play(pcm: Int16Array): Promise<void>;
}

export const canPickSpeaker = typeof AudioContext !== "undefined" && "setSinkId" in AudioContext.prototype;

/** 0..1 from a frame's RMS: -60 dB and below is 0, full scale is 1. */
export function levelOf(rms: number): number {
  if (rms <= 0) return 0;
  return Math.max(0, Math.min(1, (20 * Math.log10(rms) + 60) / 60));
}

function named(err: unknown): string {
  return err instanceof DOMException || err instanceof Error ? err.name : "";
}

async function getMic(mic: string | null): Promise<{ stream: MediaStream; missing: boolean }> {
  if (mic) {
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: { ...CAPTURE, deviceId: { exact: mic } } });
      return { stream, missing: false };
    } catch (err) {
      if (!["OverconstrainedError", "NotFoundError"].includes(named(err))) throw err;
    }
  }
  const stream = await navigator.mediaDevices.getUserMedia({ audio: CAPTURE });
  return { stream, missing: !!mic };
}

/** Picks the speaker, loads the worklets and connects the playback node. */
async function output(ctx: AudioContext, speaker: string | null) {
  let speakerMissing = false;
  if (speaker && canPickSpeaker) {
    try {
      await (ctx as any).setSinkId(speaker);
    } catch {
      speakerMissing = true;
    }
  }
  await ctx.audioWorklet.addModule(workletUrl);
  const playback = new AudioWorkletNode(ctx, "yk-playback", { numberOfInputs: 0, outputChannelCount: [2] });
  playback.connect(ctx.destination);
  return { playback, speakerMissing };
}

/** The sound system itself didn't start (not a microphone problem). */
export class SoundError extends Error {}

const SETTINGS_HINT = "Close Settings and try again.";
export const CALL_HINT = "Leave the call and call again.";

async function running(ctx: AudioContext, hint: string) {
  if (ctx.state === "suspended") await ctx.resume().catch(() => {});
  if (ctx.state !== "running") throw new SoundError(`The computer didn't start the sound system. ${hint}`);
}

/** Sound out with no microphone: a call keeps playing when the mic can't start. */
export async function openSpeaker(speaker: string | null): Promise<VoiceOut> {
  const ctx = new AudioContext({ sampleRate: RATE });
  try {
    const { playback, speakerMissing } = await output(ctx, speaker);
    await running(ctx, CALL_HINT);
    return {
      speakerMissing,
      feed: (pcm) => playback.port.postMessage(pcm),
      close: () => void ctx.close(),
    };
  } catch (err) {
    void ctx.close();
    throw err;
  }
}

export async function openVoice(opts: { mic: string | null; speaker: string | null; hint?: string }): Promise<VoiceIo> {
  const { stream, missing } = await getMic(opts.mic);
  const ctx = new AudioContext({ sampleRate: RATE });
  try {
    const { playback, speakerMissing } = await output(ctx, opts.speaker);
    const capture = new AudioWorkletNode(ctx, "yk-capture", { numberOfOutputs: 1 });
    ctx.createMediaStreamSource(stream).connect(capture);
    // A silent path to the speakers, so every engine keeps pulling the capture node.
    const mute = ctx.createGain();
    mute.gain.value = 0;
    capture.connect(mute).connect(ctx.destination);
    await running(ctx, opts.hint ?? SETTINGS_HINT);

    const levels: ((l: number) => void)[] = [];
    const frames = new Set<(f: Int16Array) => void>();
    const lost: ((r: "disconnected" | "closed") => void)[] = [];
    let ended: null | "disconnected" | "closed" = null;
    const end = (reason: "disconnected" | "closed") => {
      if (ended) return;
      ended = reason;
      for (const cb of lost) cb(reason);
    };
    capture.port.onmessage = (e: MessageEvent<{ frame: Int16Array; rms: number }>) => {
      const level = levelOf(e.data.rms);
      for (const cb of levels) cb(level);
      for (const cb of frames) cb(e.data.frame);
    };
    for (const t of stream.getAudioTracks()) t.addEventListener("ended", () => end("disconnected"));
    return {
      micMissing: missing,
      speakerMissing,
      onLevel: (cb) => levels.push(cb),
      onFrame(cb) {
        frames.add(cb);
        return () => frames.delete(cb);
      },
      onLost(cb) {
        if (ended) cb(ended);
        else lost.push(cb);
      },
      play(pcm) {
        for (let i = 0; i < pcm.length; i += FRAME) playback.port.postMessage({ clip: pcm.slice(i, i + FRAME) });
        return new Promise((r) => setTimeout(r, (pcm.length / RATE) * 1000 + 150));
      },
      feed: (pcm) => playback.port.postMessage(pcm),
      close() {
        for (const t of stream.getTracks()) t.stop();
        capture.port.onmessage = null;
        void ctx.close();
        end("closed");
      },
    };
  } catch (err) {
    for (const t of stream.getTracks()) t.stop();
    void ctx.close();
    throw err;
  }
}

export const MIC_GONE = "The microphone was disconnected. Plug it back in, then try again.";
export const MIC_SILENT = "The microphone stopped sending sound. Try again, or pick another microphone.";

/** Records `ms` of the mic, in whole frames. Fails if the mic goes away or stalls. */
export function record(io: VoiceIo, ms: number): Promise<Int16Array> {
  const want = Math.max(1, Math.round((ms / 1000) * RATE / FRAME));
  const out = new Int16Array(want * FRAME);
  let got = 0;
  return new Promise((resolve, reject) => {
    let stop = () => {};
    const timer = setTimeout(() => fail(MIC_SILENT), ms + 2000);
    const fail = (why: string) => {
      stop();
      clearTimeout(timer);
      reject(new Error(why));
    };
    stop = io.onFrame((f) => {
      out.set(f, got * FRAME);
      if (++got === want) {
        stop();
        clearTimeout(timer);
        resolve(out);
      }
    });
    io.onLost((r) => fail(r === "disconnected" ? MIC_GONE : "Stopped."));
  });
}

/** Our own echo-check sound: 200 ms tones cycling 660, 880 and 990 Hz, 300 ms apart. */
export function beeps(ms: number): Int16Array {
  const n = Math.round((ms / 1000) * RATE);
  const out = new Int16Array(n);
  const tones = [660, 880, 990];
  const on = 0.2 * RATE;
  const period = 0.5 * RATE;
  const fade = 0.01 * RATE;
  for (let i = 0; i < n; i++) {
    const k = Math.floor(i / period);
    const t = i - k * period;
    if (t >= on) continue;
    const env = Math.min(1, t / fade, (on - t) / fade);
    out[i] = Math.round(Math.sin((2 * Math.PI * tones[k % 3] * i) / RATE) * env * 0.25 * 0x7fff);
  }
  return out;
}

export async function listDevices(): Promise<{ mics: MediaDeviceInfo[]; speakers: MediaDeviceInfo[] }> {
  const all = await navigator.mediaDevices.enumerateDevices();
  const real = (d: MediaDeviceInfo) => d.deviceId && d.deviceId !== "default" && d.deviceId !== "communications";
  return {
    mics: all.filter((d) => d.kind === "audioinput" && real(d)),
    speakers: all.filter((d) => d.kind === "audiooutput" && real(d)),
  };
}

/** What went wrong with the microphone, and whether a settings page can fix it. */
export function micErrorText(err: unknown, os: string): { text: string; settings: boolean } {
  switch (named(err)) {
    case "NotAllowedError":
      if (os === "windows")
        return {
          text: "YaKluu isn't allowed to use the microphone. In Windows Settings → Privacy & security → Microphone, turn on “Microphone access” and “Let desktop apps access your microphone”.",
          settings: true,
        };
      return {
        text: "YaKluu isn't allowed to use the microphone. In System Settings → Privacy & Security → Microphone, switch YaKluu on. If it's already on, switch it off and on again — macOS can forget after an update.",
        settings: os === "macos",
      };
    case "NotFoundError":
      return { text: "No microphone found. Plug one in, then try again.", settings: false };
    case "NotReadableError":
      return { text: "The microphone is busy or not working. Close other apps using it, then try again.", settings: false };
    default:
      return {
        text: "Couldn't start the microphone: " + (err instanceof Error ? err.message : String(err)),
        settings: false,
      };
  }
}
