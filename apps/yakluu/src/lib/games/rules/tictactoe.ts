// Tic-Tac-Toe: one board, or nine small ones that make a big one.
import { isIndex, type Rules } from "../engine.ts";

/** The cell: board × 9 + where in it, both from the top left. */
export type TicTacToeMove = number;
export interface TicTacToe {
  /** 9 of them, or 81: the seat, or -1. */
  cells: number[];
  /** Nine boards: who won each; 2 if it's full and nobody did, -1 if it's still open. Else empty. */
  boards: number[];
  /** The board to play in, or -1 for any open one. */
  must: number;
  next: number;
  last: number;
  /** The three that won: cells, or boards if there are nine. */
  line: number[];
}

const LINES = [[0, 1, 2], [3, 4, 5], [6, 7, 8], [0, 3, 6], [1, 4, 7], [2, 5, 8], [0, 4, 8], [2, 4, 6]];
export const small = (s: TicTacToe, board: number) => s.cells.slice(board * 9, board * 9 + 9);

export const rules: Rules<TicTacToe, TicTacToeMove> = {
  setup: ({ opt }) => {
    const nine = opt.kind !== "classic";
    return { cells: Array(nine ? 81 : 9).fill(-1), boards: nine ? Array(9).fill(-1) : [], must: -1, next: 0, last: -1, line: [] };
  },
  act(s, seat, cell) {
    if (seat !== s.next || rules.result(s) || !allowed(s, cell)) return null;
    const cells = [...s.cells];
    cells[cell] = seat;
    const at = { ...s, cells, next: 1 - seat, last: cell };
    if (!s.boards.length) return { ...at, line: lineOf(cells, seat) };
    const boards = [...s.boards];
    const mine = small(at, Math.floor(cell / 9));
    if (lineOf(mine, seat).length) boards[Math.floor(cell / 9)] = seat;
    else if (!mine.includes(-1)) boards[Math.floor(cell / 9)] = 2;
    return { ...at, boards, must: boards[cell % 9] === -1 ? cell % 9 : -1, line: lineOf(boards, seat) };
  },
  turn: (s) => (rules.result(s) ? [] : [s.next]),
  result(s) {
    if (s.line.length) return { win: [1 - s.next] };
    if ((s.boards.length ? s.boards : s.cells).includes(-1)) return null;
    const [a, b] = won(s);
    return { win: a > b ? [0] : b > a ? [1] : [] };
  },
};

/** Whoever's turn it is may play there. */
export function allowed(s: TicTacToe, cell: number): boolean {
  if (!isIndex(cell, s.cells.length) || s.cells[cell] !== -1) return false;
  const board = Math.floor(cell / 9);
  return !s.boards.length || (s.boards[board] === -1 && (s.must === -1 || s.must === board));
}

const won = (s: TicTacToe) => [0, 1].map((seat) => s.boards.filter((b) => b === seat).length);
export const score = (s: TicTacToe) => (s.boards.length ? won(s) : ["", ""]);

const lineOf = (cells: number[], who: number) => LINES.find((l) => l.every((i) => cells[i] === who)) ?? [];
