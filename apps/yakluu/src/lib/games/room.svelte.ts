// The players of a fast game who have it open now: ready, countdown, go. If someone
// closes it, the round stops and is played again.
import type { Live } from "./board.ts";

const BEAT_MS = 1000;
const GONE_MS = 4500;
const COUNT = 3;
const RETRY_MS = 1500;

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
  /** This device. Someone may have the game open on two: the others listen to one of them. */
  private id = Math.random().toString(36).slice(2);
  private from: unknown[] = [];
  /** Rounds before this one are over, and the last one whose result I wrote down. */
  private next = 0;
  private wrote = -1;
  private closed = false;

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
    this.closed = true;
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
    if (this.me >= 0) this.live.send({ ...note, i: this.id });
  }

  /** Seat 0: `w` won the round being played. Tried until it's saved. */
  async won(w: number, play: (w: number) => Promise<boolean>) {
    const n = this.round;
    if (n < 0 || this.wrote === n) return;
    this.wrote = n;
    while (!this.closed && this.next <= n && !(await play(w))) await new Promise((r) => setTimeout(r, RETRY_MS));
  }

  /** The rounds before `n` are written down. */
  over(n: number) {
    this.next = n;
    this.stop();
  }

  private beat() {
    this.send({ k: "h", r: this.ready[this.me], o: this.out[this.me] });
    // "Go" can get lost on its way to someone, who'd be left out of the round.
    if (this.me === 0 && this.round >= 0) this.send({ k: "go", n: this.round, c: this.count });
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
    const n = (x: unknown) => (Number.isInteger(x) ? (x as number) : -1);
    if (note.i !== this.from[seat] && this.here[seat]) {
      // Their other device: only if they're ready there and not here.
      if (note.k !== "h" || n(note.r) <= this.ready[seat]) return;
    }
    this.from[seat] = note.i;
    this.heard[seat] = performance.now();
    const isNew = !this.here[seat];
    if (isNew) this.here[seat] = true;
    if (note.k === "h") {
      this.ready[seat] = n(note.r);
      this.out[seat] = n(note.o);
      // They just came: tell them where I am without waiting for the next beat.
      if (isNew) this.beat();
      this.check();
      this.tryStart();
    } else if (note.k === "go" && seat === 0 && n(note.n) >= this.next) {
      // Not on my other device, nor while someone seems to be missing.
      if (this.ready.every((r) => r >= note.n)) this.start(note.n, n(note.c));
    }
    else this.onnote(seat, note);
  }

  /** Seat 0 starts a round once everyone's ready for it. */
  private tryStart() {
    const n = this.ready[0];
    // Until they're ready for the next one, all are still ready for the one that's over.
    if (this.me !== 0 || n < this.next || this.round === n || !this.here.every(Boolean) || this.ready.some((r) => r !== n)) return;
    this.start(n);
    this.send({ k: "go", n, c: this.count });
  }

  private start(n: number, left = -1) {
    if (this.round === n) return;
    // An interrupted round begins anew for those who were out of it too.
    this.out = this.out.map(() => -1);
    clearTimeout(this.counting);
    this.round = n;
    // Between the points of one game there's no need to count.
    const count = n > 0 && this.quick ? 1 : COUNT;
    this.count = left < 0 ? count : Math.min(left, count);
    const tick = () => {
      this.count--;
      if (this.count > 0) this.counting = setTimeout(tick, 1000);
    };
    if (this.count > 0) this.counting = setTimeout(tick, 1000);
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
  // Let go of: said wherever the focus is by then, or a key would hold on.
  const held = new Map<string, KeyboardEvent>();
  const release = () => {
    for (const e of held.values()) cb(e, false);
    held.clear();
  };
  const handler = (e: KeyboardEvent) => {
    if (e.type === "keyup") {
      if (held.delete(e.code) && cb(e, false)) e.preventDefault();
      return;
    }
    if (e.ctrlKey || e.metaKey || e.altKey || (e.target as HTMLElement | null)?.closest?.("input, textarea, select, [contenteditable]")) return;
    // A focused button keeps its space bar and Enter.
    if ((e.key === " " || e.key === "Enter") && (e.target as HTMLElement | null)?.closest?.("button")) return;
    if (!cb(e, true)) return;
    held.set(e.code, e);
    e.preventDefault();
  };
  window.addEventListener("keydown", handler);
  window.addEventListener("keyup", handler);
  window.addEventListener("blur", release);
  return () => {
    window.removeEventListener("keydown", handler);
    window.removeEventListener("keyup", handler);
    window.removeEventListener("blur", release);
  };
}
