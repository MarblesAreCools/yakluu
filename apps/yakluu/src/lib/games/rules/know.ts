// How Well Do You Know Me?: one player answers about themselves, the others guess what
// they'll say, and then that player says who was right.
import type { Rules } from "../engine.ts";
import { count } from "./truth.ts";

export const LONGEST = 200;
export type KnowMove = { say: string } | { right: boolean[] };
export interface Round {
  says: string[];
  right: boolean[];
}
export interface Know {
  rounds: number;
  players: number;
  done: Round[];
  /** This round's answers, by seat. */
  now: (string | null)[];
}

/** Who's asked about in round `i`. */
export const about = (s: Know, i = s.done.length) => i % s.players;

export const rules: Rules<Know, KnowMove> = {
  setup: ({ players, opt }) => ({ rounds: count(opt.rounds), players, done: [], now: Array(players).fill(null) }),
  act(s, seat, m) {
    if (s.done.length >= s.rounds) return null;
    if ("say" in m) {
      if (typeof m.say !== "string" || !m.say.trim() || m.say.length > LONGEST || s.now[seat] !== null) return null;
      return { ...s, now: s.now.map((x, i) => (i === seat ? m.say.trim() : x)) };
    }
    if (seat !== about(s) || s.now.includes(null) || !Array.isArray(m.right) || m.right.length !== s.players) return null;
    const right = m.right.map((x, i) => x === true && i !== seat);
    return { ...s, done: [...s.done, { says: s.now as string[], right }], now: s.now.map(() => null) };
  },
  turn(s) {
    if (s.done.length >= s.rounds) return [];
    const missing = s.now.flatMap((x, i) => (x === null ? [i] : []));
    return missing.length ? missing : [about(s)];
  },
  result(s) {
    if (s.done.length < s.rounds) return null;
    const p = score(s);
    return { win: p.flatMap((x, i) => (x === Math.max(...p) ? [i] : [])) };
  },
};

export const score = (s: Know) => Array.from({ length: s.players }, (_, i) => s.done.filter((r) => r.right[i]).length);
