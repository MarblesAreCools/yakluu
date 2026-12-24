// Races everyone runs alone (React, Merge, Mines): each sends one result, the best wins.
import type { Rules } from "../engine.ts";

/** Higher is better. `note` is how people read it: "231 ms". */
export interface BestMove {
  score: number;
  note?: string;
}
export interface Best {
  /** By seat; null until they've finished. */
  done: (BestMove | null)[];
}

const LONGEST = 40;
const MOST = 1e9;

export const rules: Rules<Best, BestMove> = {
  setup: ({ players }) => ({ done: Array(players).fill(null) }),
  act(s, seat, m) {
    if (s.done[seat] !== null || typeof m !== "object" || m === null) return null;
    const { score, note } = m;
    if (typeof score !== "number" || !(Math.abs(score) <= MOST)) return null;
    if (note !== undefined && (typeof note !== "string" || note.length > LONGEST)) return null;
    // -0 would come back from JSON as 0.
    const mine = { score: score + 0, ...(note === undefined ? {} : { note }) };
    return { done: s.done.map((d, i) => (i === seat ? mine : d)) };
  },
  turn: (s) => s.done.flatMap((d, i) => (d ? [] : [i])),
  result(s) {
    if (s.done.includes(null)) return null;
    const top = Math.max(...s.done.map((d) => d!.score));
    return { win: s.done.flatMap((d, i) => (d!.score === top ? [i] : [])) };
  },
};

export const said = (d: BestMove) => d.note ?? d.score;
/** Whoever hasn't played yet mustn't know what there is to beat. */
export const score = (s: Best) => s.done.map((d) => (!d ? "…" : s.done.includes(null) ? "✓" : said(d)));

/** For those still to go. */
export function ahead(s: Best, names: string[]): string {
  const who = names.filter((_, i) => s.done[i]);
  if (!who.length) return "";
  return `${new Intl.ListFormat("en").format(who)} ${who.length > 1 ? "have" : "has"} finished. Your turn: beat ${who.length > 1 ? "them" : "it"}!`;
}

/** Best first; those who haven't finished come last, with place 0. */
export function ranking(s: Best): { seat: number; place: number; got: BestMove | null }[] {
  const better = (score: number) => s.done.filter((d) => d && d.score > score).length;
  return s.done
    .map((got, seat) => ({ seat, got, place: got ? better(got.score) + 1 : 0 }))
    .sort((a, b) => (a.place || Infinity) - (b.place || Infinity) || a.seat - b.seat);
}
