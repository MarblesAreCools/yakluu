// Four in a Row: drop discs into columns.
import { isIndex, type Rules } from "../engine.ts";

export const COLS = 7;
export const ROWS = 6;
/** The column. */
export type FourMove = number;
export interface Four {
  /** From the top left, row by row: the seat whose disc is there, or -1. */
  cells: number[];
  next: number;
  last: number;
  /** The four that won. */
  line: number[];
}

export const rules: Rules<Four, FourMove> = {
  setup: () => ({ cells: Array(COLS * ROWS).fill(-1), next: 0, last: -1, line: [] }),
  act(s, seat, col) {
    if (seat !== s.next || s.line.length || !isIndex(col, COLS)) return null;
    let row = ROWS - 1;
    while (row >= 0 && s.cells[row * COLS + col] !== -1) row--;
    if (row < 0) return null;
    const cells = [...s.cells];
    const last = row * COLS + col;
    cells[last] = seat;
    return { cells, next: 1 - seat, last, line: lineThrough(cells, last) };
  },
  turn: (s) => (rules.result(s) ? [] : [s.next]),
  result(s) {
    if (s.line.length) return { win: [1 - s.next] };
    return s.cells.includes(-1) ? null : { win: [] };
  },
};

function lineThrough(cells: number[], at: number): number[] {
  const who = cells[at];
  for (const [dx, dy] of [[1, 0], [0, 1], [1, 1], [1, -1]]) {
    const line = [at];
    for (const way of [1, -1]) {
      let x = (at % COLS) + dx * way;
      let y = Math.floor(at / COLS) + dy * way;
      while (x >= 0 && x < COLS && y >= 0 && y < ROWS && cells[y * COLS + x] === who) {
        line.push(y * COLS + x);
        x += dx * way;
        y += dy * way;
      }
    }
    if (line.length >= 4) return line;
  }
  return [];
}
