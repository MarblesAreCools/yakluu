// Dots and Boxes: draw lines, and whoever closes a box gets it.
import { isIndex, type Rules } from "../engine.ts";

/** The line: first all that lie flat, row by row, then those that stand. */
export type DotsMove = number;
export interface Dots {
  /** Boxes in a row. */
  size: number;
  players: number;
  /** Who drew each, or -1. */
  lines: number[];
  /** Whose each is, or -1. */
  boxes: number[];
  next: number;
  last: number;
}

export const rules: Rules<Dots, DotsMove> = {
  setup: ({ players, opt }) => {
    const size = [3, 5, 7].includes(opt.size as number) ? (opt.size as number) : 5;
    return { size, players, lines: Array(2 * size * (size + 1)).fill(-1), boxes: Array(size * size).fill(-1), next: 0, last: -1 };
  },
  act(s, seat, line) {
    if (seat !== s.next || !isIndex(line, s.lines.length) || s.lines[line] !== -1) return null;
    const lines = s.lines.with(line, seat);
    const boxes = s.boxes.map((b, i) => (b === -1 && around(s.size, i).every((l) => lines[l] !== -1) ? seat : b));
    const closed = boxes.some((b, i) => b !== s.boxes[i]);
    return { ...s, lines, boxes, next: closed ? seat : (seat + 1) % s.players, last: line };
  },
  turn: (s) => (rules.result(s) ? [] : [s.next]),
  result(s) {
    if (s.boxes.includes(-1)) return null;
    const n = score(s);
    return { win: n.flatMap((x, seat) => (x === Math.max(...n) ? [seat] : [])) };
  },
};

export const score = (s: Dots) => Array.from({ length: s.players }, (_, seat) => s.boxes.filter((b) => b === seat).length);

/** The four lines of a box: above, below, left, right. */
export function around(size: number, box: number): number[] {
  const x = box % size;
  const y = Math.floor(box / size);
  const left = size * (size + 1) + y * (size + 1) + x;
  return [box, box + size, left, left + 1];
}
