// The players of a fast game who have it open now: ready, countdown, go. If someone
// closes it, the round stops and is played again.
import type { Live } from "./board.ts";

const BEAT_MS = 1000;
const GONE_MS = 4500;
const COUNT = 3;

export class Room {
  /** By seat: when they were last heard, the round they're ready for, and the round they're out of. */
  private heard: number[];
  ready = $state<number[]>([]);
  out = $state<number[]>([]);
  here = $state<boolean[]>([]);
  /** The round being played or counted down to, or -1. */
  round = $state(-1);
  /** Seconds to go, 0 while playing. */
  count = $state(0);
  private live: Live;
  private me: number;
  private stops: (() => void)[] = [];
  private counting: ReturnType<typeof setTimeout> | undefined;

  constructor(live: Live, me: number, players: number, private onnote: (seat: number, note: any) => void) {
    this.live = live;
    this.me = me;
    this.heard = Array(players).fill(-Infinity);
    this.ready = Array(players).fill(-1);
    this.out = Array(players).fill(-1);
    this.here = Array.from({ length: players }, (_, i) => i === me);
    const beat = setInterval(() => this.beat(), BEAT_MS);
    this.stops.push(live.on((seat, note) => this.hear(seat, note)), () => clearInterval(beat), () => clearTimeout(this.counting));
    this.beat();
  }

  close() {
    for (const stop of this.stops) stop();
  }

  /** I'm ready for round `n`. */
  setReady(n: number) {
    this.ready[this.me] = n;
    this.beat();
    this.tryStart();
  }

  /** I'm out of round `n`. Said again and again, so it can't get lost. */
  setOut(n: number) {
    this.out[this.me] = n;
    this.beat();
  }

  send(note: object) {
    if (this.me >= 0) this.live.send(note);
  }

  private beat() {
    if (this.me >= 0) this.live.send({ k: "h", r: this.ready[this.me], o: this.out[this.me] });
    // "Go" can get lost on its way to one of several, who'd be left out of the round.
    if (this.me === 0 && this.round >= 0 && this.count > 0) this.live.send({ k: "go", n: this.round });
    const now = performance.now();
    this.here.forEach((was, i) => {
      const is = i === this.me || now - this.heard[i] < GONE_MS;
      if (is !== was) this.here[i] = is;
      if (!is) this.ready[i] = -1;
    });
    this.check();
  }

  private hear(seat: number, note: any) {
    if (seat === this.me) return;
    this.heard[seat] = performance.now();
    const isNew = !this.here[seat];
    if (isNew) this.here[seat] = true;
    if (note.k === "h") {
      const n = (x: unknown) => (Number.isInteger(x) ? (x as number) : -1);
      this.ready[seat] = n(note.r);
      this.out[seat] = n(note.o);
      // They just came: tell them where I am without waiting for the next beat.
      if (isNew) this.beat();
      this.check();
      this.tryStart();
    } else if (note.k === "go" && seat === 0 && Number.isInteger(note.n)) this.start(note.n);
    else this.onnote(seat, note);
  }

  /** Seat 0 starts a round once everyone's ready for it. */
  private tryStart() {
    const n = this.ready[0];
    if (this.me !== 0 || n < 0 || this.round === n || !this.here.every(Boolean) || this.ready.some((r) => r !== n)) return;
    this.live.send({ k: "go", n });
    this.start(n);
  }

  private start(n: number) {
    if (this.round === n) return;
    clearTimeout(this.counting);
    this.round = n;
    // Between the points of one game there's no need to count.
    this.count = n > 0 && this.quick ? 1 : COUNT;
    const tick = () => {
      this.count--;
      if (this.count > 0) this.counting = setTimeout(tick, 1000);
    };
    this.counting = setTimeout(tick, 1000);
  }

  /** One second between rounds instead of three. */
  quick = false;

  private check() {
    if (this.round >= 0 && this.ready.some((r, i) => (i !== this.me || this.me >= 0) && r < this.round)) this.stop();
  }

  /** The round is over, or can't go on. */
  stop() {
    clearTimeout(this.counting);
    this.round = -1;
    this.count = 0;
  }
}

/** Calls `cb` for keys that aren't being typed into a text field. True means it was used. */
export function onKeys(cb: (e: KeyboardEvent, down: boolean) => boolean): () => void {
  const handler = (e: KeyboardEvent) => {
    if (e.ctrlKey || e.metaKey || e.altKey || (e.target as HTMLElement | null)?.closest?.("input, textarea, select, [contenteditable]")) return;
    // A focused button keeps its space bar and Enter.
    if ((e.key === " " || e.key === "Enter") && (e.target as HTMLElement | null)?.closest?.("button")) return;
    if (cb(e, e.type === "keydown")) e.preventDefault();
  };
  window.addEventListener("keydown", handler);
  window.addEventListener("keyup", handler);
  return () => {
    window.removeEventListener("keydown", handler);
    window.removeEventListener("keyup", handler);
  };
}
