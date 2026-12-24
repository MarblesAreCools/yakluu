// Two Truths and a Lie: everyone writes three things, the others look for the lie.
import { isIndex, type Rules } from "../engine.ts";

export const LONGEST = 160;
export type LieMove = { say: [string, string, string]; lie: number } | { of: number; lie: number };
export interface Lie {
  said: ({ say: string[]; lie: number } | null)[];
  /** guess[i][j]: what seat i took for seat j's lie, or -1. */
  guess: number[][];
}

const left = (s: Lie, seat: number) => s.guess[seat].some((g, j) => j !== seat && g === -1);

export const rules: Rules<Lie, LieMove> = {
  setup: ({ players }) => ({ said: Array(players).fill(null), guess: Array.from({ length: players }, () => Array(players).fill(-1)) }),
  act(s, seat, m) {
    if (!isIndex(m.lie, 3)) return null;
    if ("say" in m) {
      if (s.said[seat] || !Array.isArray(m.say) || m.say.length !== 3) return null;
      if (m.say.some((x) => typeof x !== "string" || !x.trim() || x.length > LONGEST)) return null;
      return { ...s, said: s.said.map((x, i) => (i === seat ? { say: m.say.map((t) => t.trim()), lie: m.lie } : x)) };
    }
    if (!isIndex(m.of, s.said.length) || m.of === seat || !s.said[m.of] || s.guess[seat][m.of] !== -1) return null;
    return { ...s, guess: s.guess.map((g, i) => (i === seat ? g.map((x, j) => (j === m.of ? m.lie : x)) : g)) };
  },
  turn(s) {
    const ready = (i: number) => !s.said[i] || s.guess[i].some((g, j) => j !== i && g === -1 && s.said[j]);
    return s.said.flatMap((_, i) => (ready(i) ? [i] : []));
  },
  result(s) {
    if (s.said.some((x, i) => !x || left(s, i))) return null;
    const p = score(s);
    return { win: p.flatMap((x, i) => (x === Math.max(...p) ? [i] : [])) };
  },
};

/** One for each lie found, and one for each player taken in. */
export function score(s: Lie): number[] {
  const p = s.said.map(() => 0);
  s.guess.forEach((g, i) => g.forEach((x, j) => {
    if (x !== -1 && s.said[j]) p[x === s.said[j].lie ? i : j]++;
  }));
  return p;
}
