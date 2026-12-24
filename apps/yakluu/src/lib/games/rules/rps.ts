// Rock Paper Scissors: both choose in secret, first to so many wins.
import { isIndex, type Rules } from "../engine.ts";

export const HANDS = ["Rock", "Paper", "Scissors"];
/** Which hand. */
export type RpsMove = number;
export interface Rps {
  to: number;
  /** This round's, by seat: null until they've chosen. */
  picks: (number | null)[];
  /** The rounds before. */
  rounds: [number, number][];
}

export const rules: Rules<Rps, RpsMove> = {
  setup: ({ opt }) => ({ to: [1, 3, 5].includes(opt.to as number) ? (opt.to as number) : 3, picks: [null, null], rounds: [] }),
  act(s, seat, hand) {
    if (rules.result(s) || s.picks[seat] !== null || !isIndex(hand, 3)) return null;
    const picks = s.picks.map((p, i) => (i === seat ? hand : p));
    if (picks.includes(null)) return { ...s, picks };
    return { ...s, picks: [null, null], rounds: [...s.rounds, picks as [number, number]] };
  },
  turn: (s) => (rules.result(s) ? [] : [0, 1].filter((p) => s.picks[p] === null)),
  result(s) {
    const won = score(s).indexOf(s.to);
    return won === -1 ? null : { win: [won] };
  },
};

/** The seat that won a round, or -1 if both had the same. */
export const winner = ([a, b]: [number, number]) => (a === b ? -1 : (a - b + 3) % 3 === 1 ? 0 : 1);
export const score = (s: Rps) => [0, 1].map((p) => s.rounds.filter((r) => winner(r) === p).length);
