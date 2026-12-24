// Mancala, the way called Kalah: six pits each, four stones in every one.
import { isIndex, type Rules } from "../engine.ts";

/** One of your own pits, from your left. */
export type MancalaMove = number;
export interface Mancala {
  /** The way stones go: seat 0's six pits and store (6), then seat 1's (7 to 12, and 13). */
  pits: number[];
  next: number;
  /** The pit that was just emptied, or -1. */
  from: number;
  /** Where its stones went, one by one. */
  sown: number[];
  /** The two pits whose stones the last one took into the store, and how many. */
  took: number[];
  prize: number;
  /** By seat: what was left in their pits at the end. It went to their store. */
  rest: number[];
}

const store = (seat: number) => 6 + seat * 7;

export const rules: Rules<Mancala, MancalaMove> = {
  setup: () => ({ pits: Array.from({ length: 14 }, (_, i) => (i % 7 === 6 ? 0 : 4)), next: 0, from: -1, sown: [], took: [], prize: 0, rest: [] }),
  act(s, seat, pit) {
    if (seat !== s.next || s.rest.length || !isIndex(pit, 6)) return null;
    const from = seat * 7 + pit;
    if (!s.pits[from]) return null;
    const pits = [...s.pits];
    const sown: number[] = [];
    let at = from;
    for (let left = pits[from], i = (pits[from] = 0); i < left; i++) {
      at = (at + 1) % 14;
      if (at === store(1 - seat)) at = (at + 1) % 14;
      pits[at]++;
      sown.push(at);
    }
    const mine = Math.floor(at / 7) === seat && at !== store(seat);
    const took = mine && pits[at] === 1 && pits[12 - at] ? [at, 12 - at] : [];
    const prize = took.reduce((n, i) => n + pits[i], 0);
    for (const i of took) pits[i] = 0;
    pits[store(seat)] += prize;
    const left = [0, 1].map((who) => pits.slice(who * 7, who * 7 + 6).reduce((a, b) => a + b));
    const done = left.includes(0);
    if (done)
      for (const who of [0, 1]) {
        pits.fill(0, who * 7, who * 7 + 6);
        pits[store(who)] += left[who];
      }
    return { pits, next: at === store(seat) ? seat : 1 - seat, from, sown, took, prize, rest: done ? left : [] };
  },
  turn: (s) => (s.rest.length ? [] : [s.next]),
  result(s) {
    if (!s.rest.length) return null;
    const [a, b] = score(s);
    return { win: a > b ? [0] : b > a ? [1] : [] };
  },
};

export const score = (s: Mancala) => [s.pits[6], s.pits[13]];
