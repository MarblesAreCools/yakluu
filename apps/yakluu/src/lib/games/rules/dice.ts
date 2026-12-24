// Five Dice: three rolls a turn, thirteen boxes to fill.
import { isIndex, rng, type Rules } from "../engine.ts";

export const BOXES = [
  "Ones", "Twos", "Threes", "Fours", "Fives", "Sixes",
  "Three of a kind", "Four of a kind", "Full house", "Small straight", "Large straight", "Five of a kind", "Chance",
];
export const FIVE = 11;
export const ROLLS = 3;
export const BONUS = 35;
export const BONUS_FROM = 63;

/** Roll all but the ones held (0 to 4), or write the points in a box. */
export type DiceMove = { hold: number[] } | { box: number };
export type Sheet = (number | null)[];
export interface Dice {
  seed: number;
  sheets: Sheet[];
  /** By seat: five of a kind again after the first gave 50, 100 each. */
  extra: number[];
  next: number;
  /** Empty before the first roll. */
  dice: number[];
  /** Which ones the last roll left alone. */
  held: number[];
  /** How many this turn. */
  rolls: number;
  /** How many in the whole game. */
  count: number;
  /** What was written last; box -1 at the start. */
  last: { seat: number; box: number; points: number };
}

export const rules: Rules<Dice, DiceMove> = {
  setup: ({ seed, players }) => ({
    seed, sheets: Array.from({ length: players }, () => Array(BOXES.length).fill(null)), extra: Array(players).fill(0),
    next: 0, dice: [], held: [], rolls: 0, count: 0, last: { seat: -1, box: -1, points: 0 },
  }),
  act(s, seat, m) {
    if (rules.result(s) || seat !== s.next || typeof m !== "object" || m === null || "hold" in m === "box" in m) return null;
    if ("hold" in m) {
      const { hold } = m;
      if (s.rolls === ROLLS || !Array.isArray(hold) || hold.length >= 5) return null;
      if (!hold.every((d) => isIndex(d, 5)) || new Set(hold).size !== hold.length || (hold.length && !s.rolls)) return null;
      const r = rng(s.seed, `roll${s.count}`);
      const dice = Array.from({ length: 5 }, () => 1 + Math.floor(r() * 6)).map((d, i) => (hold.includes(i) ? s.dice[i] : d));
      return { ...s, dice, held: [...hold], rolls: s.rolls + 1, count: s.count + 1 };
    }
    const sheet = s.sheets[seat];
    if (!s.rolls || !isIndex(m.box, BOXES.length) || sheet[m.box] !== null) return null;
    const got = points(s.dice, m.box, sheet);
    const more = same(s.dice) === 5 && sheet[FIVE] === 50 ? 1 : 0;
    return {
      ...s, sheets: s.sheets.map((x, p) => (p === seat ? x.map((v, i) => (i === m.box ? got : v)) : x)),
      extra: s.extra.map((x, p) => (p === seat ? x + more : x)),
      next: (seat + 1) % s.sheets.length, dice: [], held: [], rolls: 0, last: { seat, box: m.box, points: got + more * 100 },
    };
  },
  turn: (s) => (rules.result(s) ? [] : [s.next]),
  result(s) {
    if (s.sheets.some((x) => x.includes(null))) return null;
    const all = score(s);
    return { win: all.flatMap((t, p) => (t === Math.max(...all) ? [p] : [])) };
  },
};

export const score = (s: Dice) => s.sheets.map((_, p) => total(s, p));

const sum = (list: Sheet) => list.reduce<number>((a, b) => a + (b ?? 0), 0);
/** The first six boxes, without the bonus. */
export const upper = (sheet: Sheet) => sum(sheet.slice(0, 6));
export const bonus = (sheet: Sheet) => (upper(sheet) >= BONUS_FROM ? BONUS : 0);
export const total = (s: Dice, p: number) => sum(s.sheets[p]) + bonus(s.sheets[p]) + s.extra[p] * 100;

/** How many there are of what there's most of. */
const same = (dice: number[]) => Math.max(...dice.map((d) => dice.filter((x) => x === d).length));

/** What these dice would give in a box. */
export function points(dice: number[], box: number, sheet: Sheet): number {
  const most = same(dice);
  // Five of a kind counts as anything once its own two boxes are taken.
  const joker = most === 5 && sheet[FIVE] !== null && sheet[dice[0] - 1] !== null;
  const run = (n: number) => [1, 2, 3].some((from) => from + n <= 7 && Array.from({ length: n }, (_, i) => from + i).every((d) => dice.includes(d)));
  switch (box) {
    case 6: return most >= 3 ? sum(dice) : 0;
    case 7: return most >= 4 ? sum(dice) : 0;
    case 8: return joker || (most === 3 && new Set(dice).size === 2) ? 25 : 0;
    case 9: return joker || run(4) ? 30 : 0;
    case 10: return joker || run(5) ? 40 : 0;
    case FIVE: return most === 5 ? 50 : 0;
    case 12: return sum(dice);
    default: return sum(dice.filter((d) => d === box + 1));
  }
}
