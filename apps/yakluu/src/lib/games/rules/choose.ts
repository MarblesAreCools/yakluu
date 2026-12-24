// Would You Rather, Never Have I Ever, Most Likely To, This or That: everyone picks one of
// a few answers to each question, at their own pace.
import { isIndex, type Rules } from "../engine.ts";
import { count } from "./truth.ts";

export interface Choose {
  rounds: number;
  options: number;
  /** By seat: what they picked, question by question. */
  a: number[][];
}

export const rules: Rules<Choose, number> = {
  // Two answers, or as many as there are players (Most Likely To).
  setup: ({ players, opt }) => ({ rounds: count(opt.rounds), options: Math.max(2, players), a: Array.from({ length: players }, () => []) }),
  act(s, seat, m) {
    if (!isIndex(m, s.options) || s.a[seat].length >= s.rounds) return null;
    return { ...s, a: s.a.map((l, i) => (i === seat ? [...l, m] : l)) };
  },
  turn: (s) => s.a.flatMap((l, i) => (l.length < s.rounds ? [i] : [])),
  result(s) {
    if (s.a.some((l) => l.length < s.rounds)) return null;
    const same = s.a[0].filter((x, i) => s.a.every((l) => l[i] === x)).length;
    return { win: [], text: `You ${s.a.length > 2 ? "all " : ""}chose the same ${same} out of ${s.rounds} times` };
  },
};

export const score = (s: Choose) => s.a.map((l) => `${l.length}/${s.rounds}`);
