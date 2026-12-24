// Fast games are played live (room.svelte.ts); all that's kept is who won each round.
// Seat 0's app says so.
import type { Rules } from "../engine.ts";

export interface Rounds {
  to: number;
  wins: number[];
  /** Rounds played, draws too. */
  n: number;
  last: number;
}
/** Too many draws in a row to go on forever. */
const MOST = 200;

export const rules: Rules<Rounds, number> = {
  setup: ({ players, opt }) => ({ to: Math.min(20, Math.max(1, Math.floor(Number(opt.to)) || 3)), wins: Array(players).fill(0), n: 0, last: -1 }),
  act(s, seat, w) {
    if (seat !== 0 || rules.result(s) || !Number.isInteger(w) || w < -1 || w >= s.wins.length) return null;
    return { ...s, wins: s.wins.map((x, i) => (i === w ? x + 1 : x)), n: s.n + 1, last: w };
  },
  turn: (s) => (rules.result(s) ? [] : s.wins.map((_, i) => i)),
  result(s) {
    const best = Math.max(...s.wins);
    if (best < s.to && s.n < MOST) return null;
    return { win: best ? s.wins.flatMap((x, i) => (x === best ? [i] : [])) : [] };
  },
};

export const score = (s: Rounds) => s.wins;
