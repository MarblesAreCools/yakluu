// Reversi: close theirs in and they turn into yours.
import { isIndex, type Rules } from "../engine.ts";

/** The square, from the top left. */
export type ReversiMove = number;
export interface Reversi {
  /** The seat whose disc is there, or -1. */
  cells: number[];
  /** -1 once nobody can move. */
  next: number;
  last: number;
  /** The ones that just turned over. */
  flipped: number[];
  /** The other one couldn't move, so it's the same one's turn again. */
  passed: boolean;
}

export const rules: Rules<Reversi, ReversiMove> = {
  setup: () => {
    const cells = Array(64).fill(-1);
    cells[28] = cells[35] = 0;
    cells[27] = cells[36] = 1;
    return { cells, next: 0, last: -1, flipped: [], passed: false };
  },
  act(s, seat, at) {
    if (seat !== s.next || !isIndex(at, 64)) return null;
    const flipped = flips(s.cells, seat, at);
    if (!flipped.length) return null;
    const cells = [...s.cells];
    for (const i of [at, ...flipped]) cells[i] = seat;
    const passed = !canMove(cells, 1 - seat);
    return { cells, next: !passed ? 1 - seat : canMove(cells, seat) ? seat : -1, last: at, flipped, passed };
  },
  turn: (s) => (s.next === -1 ? [] : [s.next]),
  result(s) {
    if (s.next !== -1) return null;
    const [a, b] = score(s);
    return { win: a > b ? [0] : b > a ? [1] : [] };
  },
};

export const score = (s: Reversi) => [0, 1].map((seat) => s.cells.filter((c) => c === seat).length);
const canMove = (cells: number[], seat: number) => cells.some((_, i) => flips(cells, seat, i).length > 0);

/** What would turn over if `seat` played there: nothing if it may not. */
export function flips(cells: number[], seat: number, at: number): number[] {
  if (cells[at] !== -1) return [];
  const out: number[] = [];
  for (const dy of [-1, 0, 1])
    for (const dx of [-1, 0, 1]) {
      if (!dx && !dy) continue;
      const row: number[] = [];
      let x = (at % 8) + dx;
      let y = (at >> 3) + dy;
      const here = () => (x < 0 || x > 7 || y < 0 || y > 7 ? -1 : cells[y * 8 + x]);
      for (; here() === 1 - seat; x += dx, y += dy) row.push(y * 8 + x);
      if (here() === seat) out.push(...row);
    }
  return out;
}
