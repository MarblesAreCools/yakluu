// The page's side of a call's sound: the mic goes to the core in batches,
// and what the other person says comes back and is played.
import { api } from "../api";
import { CALL_HINT, MIC_GONE, micErrorText, openSpeaker, openVoice, SoundError, type VoiceOut } from "./audio";

/** Two 20 ms frames of 16-bit samples per call_audio. */
const BATCH = 2;
const FRAME_BYTES = 1920;

export interface CallAudio {
  stop(): void;
}

/** Starts the call's sound. If the mic can't start (or goes away), `onMicError` says why and you still hear. */
export async function startCallAudio(onMicError: (text: string) => void): Promise<CallAudio> {
  const [settings, os] = await Promise.all([
    api.getVoiceSettings().catch(() => null),
    api.osName().catch(() => ""),
  ]);
  const speaker = settings?.speaker ?? null;
  let out: VoiceOut;
  try {
    const io = await openVoice({ mic: settings?.mic ?? null, speaker, hint: CALL_HINT });
    let batch = new Uint8Array(BATCH * FRAME_BYTES);
    let n = 0;
    io.onFrame((f) => {
      batch.set(new Uint8Array(f.buffer, f.byteOffset, FRAME_BYTES), n * FRAME_BYTES);
      if (++n < BATCH) return;
      const full = batch;
      batch = new Uint8Array(BATCH * FRAME_BYTES);
      n = 0;
      api.callAudio(full).catch(() => {});
    });
    io.onLost((why) => {
      if (why === "disconnected") onMicError(MIC_GONE);
    });
    out = io;
  } catch (err) {
    // No sound at all: say so (the speaker would fail the same way).
    if (err instanceof SoundError) {
      onMicError(err.message);
      return { stop() {} };
    }
    onMicError(micErrorText(err, os).text);
    try {
      out = await openSpeaker(speaker);
    } catch (e) {
      onMicError(e instanceof Error ? e.message : String(e));
      return { stop() {} };
    }
  }
  const channel = await api.callListen((pcm) => out.feed(pcm)).catch(() => null);
  let stopped = false;
  return {
    stop() {
      if (stopped) return;
      stopped = true;
      if (channel) channel.onmessage = () => {};
      out.close();
    },
  };
}
