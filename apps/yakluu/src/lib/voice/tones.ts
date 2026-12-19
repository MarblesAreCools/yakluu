// Our own call sounds, made here with oscillators (nothing is recorded or copied).
// Each tone marks <html data-tone="ring|ringback"> while it plays, for tests.

export interface Tone {
  stop(): void;
}

let ctx: AudioContext | null = null;

function context(): AudioContext | null {
  try {
    ctx ??= new AudioContext();
  } catch {
    return null;
  }
  if (ctx.state === "suspended") ctx.resume().catch(() => {});
  return ctx;
}

/** Wakes the sound system on the first click or key press anywhere, so a ring can play later. */
export function unlockAudio(): void {
  const wake = () => {
    if (context()?.state === "running") {
      removeEventListener("pointerdown", wake, true);
      removeEventListener("keydown", wake, true);
    }
  };
  addEventListener("pointerdown", wake, true);
  addEventListener("keydown", wake, true);
}

type Note = { hz: number; at: number; ms: number };

function play(kind: "ring" | "ringback", everyMs: number, gain: number, notes: Note[]): Tone {
  const root = document.documentElement;
  root.dataset.tone = kind;
  const live = new Set<OscillatorNode>();
  const beat = () => {
    const c = context();
    if (!c || c.state !== "running") return;
    const t0 = c.currentTime + 0.02;
    for (const n of notes) {
      const osc = c.createOscillator();
      const env = c.createGain();
      const start = t0 + n.at / 1000;
      const end = start + n.ms / 1000;
      osc.frequency.value = n.hz;
      // 20 ms in and out, so the notes never click.
      env.gain.setValueAtTime(0, start);
      env.gain.linearRampToValueAtTime(gain, start + 0.02);
      env.gain.setValueAtTime(gain, end - 0.02);
      env.gain.linearRampToValueAtTime(0, end);
      osc.connect(env).connect(c.destination);
      osc.onended = () => live.delete(osc);
      live.add(osc);
      osc.start(start);
      osc.stop(end);
    }
  };
  beat();
  const timer = setInterval(beat, everyMs);
  return {
    stop() {
      clearInterval(timer);
      for (const osc of live) {
        try {
          osc.stop();
        } catch {
          // Already stopped.
        }
      }
      live.clear();
      if (root.dataset.tone === kind) root.dataset.tone = "";
    },
  };
}

/** Someone is calling: 660 Hz then 880 Hz, every 2 s. */
export const ring = (): Tone =>
  play("ring", 2000, 0.25, [
    { hz: 660, at: 0, ms: 180 },
    { hz: 880, at: 180, ms: 180 },
  ]);

/** We're calling and it's ringing there: 520 Hz for 400 ms, every 3 s. */
export const ringback = (): Tone => play("ringback", 3000, 0.12, [{ hz: 520, at: 0, ms: 400 }]);
