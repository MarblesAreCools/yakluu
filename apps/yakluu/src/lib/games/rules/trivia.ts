// Trivia: everyone answers the same questions, at their own pace. The faster, the better.
import { isIndex, rng, shuffled, type Rules } from "../engine.ts";

/** Tenths of a second for each question. */
export const TIME = 200;
export interface Answer {
  /** Which one, as they're shown; -1 when the time ran out. */
  a: number;
  /** How long it took, in tenths of a second. */
  t: number;
}
export interface Trivia {
  seed: number;
  rounds: number;
  /** By seat. */
  answers: Answer[][];
}

export const rules: Rules<Trivia, Answer> = {
  setup: ({ seed, players, opt }) => ({ seed, rounds: opt.rounds === 20 ? 20 : 10, answers: Array.from({ length: players }, () => []) }),
  act(s, seat, m) {
    const mine = s.answers[seat];
    if (mine.length === s.rounds || !(isIndex(m?.a, 4) || m?.a === -1) || !isIndex(m.t, TIME + 1)) return null;
    return { ...s, answers: s.answers.map((list, i) => (i === seat ? [...list, { a: m.a, t: m.t }] : list)) };
  },
  turn: (s) => s.answers.flatMap((list, i) => (list.length < s.rounds ? [i] : [])),
  result(s) {
    if (rules.turn(s).length) return null;
    const all = score(s);
    const best = Math.max(...all);
    return { win: all.flatMap((n, i) => (n === best ? [i] : [])) };
  },
};

/** Where each of a question's options is shown: by place, which one (0 is the right one). */
export const order = (seed: number, i: number) => shuffled([0, 1, 2, 3], rng(seed, `options${i}`));

/** How a seat did at a question, once it has. */
export function answered(s: Trivia, seat: number, i: number): (Answer & { right: boolean; points: number }) | null {
  const m = s.answers[seat][i];
  if (!m) return null;
  const right = order(s.seed, i)[m.a] === 0;
  return { ...m, right, points: right ? 100 + Math.round(50 * (1 - m.t / TIME)) : 0 };
}

/** Only questions everyone's answered: it would say how they went. */
export function score(s: Trivia): number[] {
  const done = Math.min(...s.answers.map((list) => list.length));
  return s.answers.map((list, seat) => list.slice(0, done).reduce((sum, _, i) => sum + answered(s, seat, i)!.points, 0));
}
