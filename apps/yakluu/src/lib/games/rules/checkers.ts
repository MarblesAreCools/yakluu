// Checkers, American rules: 8 by 8, and a jump has to be made.
import type { Rules } from "../engine.ts";

/** One step or jump: from, to. After a jump that can go on, the same seat goes again. */
export type CheckersMove = [number, number];
export interface Checkers {
  /** 64 letters, from the top left: a and A are seat 0's man and king, b and B seat 1's, "." is empty. */
  cells: string;
  next: number;
  /** The piece in the middle of a row of jumps, or -1. */
  mid: number;
  /** Where the last one to move has been this turn. */
  path: number[];
  /** What it jumped over. */
  gone: number[];
  /** Moves since a jump or since a man moved. */
  quiet: number;
}

const MOST_QUIET = 80;

export const rules: Rules<Checkers, CheckersMove> = {
  setup: () => {
    const row = (y: number) => (y < 3 ? "b" : y > 4 ? "a" : ".");
    return from(Array.from({ length: 64 }, (_, i) => (((i >> 3) + i) % 2 ? row(i >> 3) : ".")).join(""));
  },
  act(s, seat, m) {
    if (seat !== s.next || s.quiet >= MOST_QUIET || !Array.isArray(m) || m.length !== 2) return null;
    if (!moves(s).some(([a, b]) => a === m[0] && b === m[1])) return null;
    const [at, to] = m;
    const cells = [...s.cells];
    const man = cells[at] === cells[at].toLowerCase();
    const crowned = man && to >> 3 === (seat ? 7 : 0);
    cells[to] = crowned ? cells[at].toUpperCase() : cells[at];
    cells[at] = ".";
    const jump = Math.abs(to - at) > 9;
    const over = (at + to) / 2;
    if (jump) cells[over] = ".";
    const going = s.mid !== -1;
    const after: Checkers = {
      cells: cells.join(""),
      next: seat,
      mid: to,
      path: [...(going ? s.path : [at]), to],
      gone: [...(going ? s.gone : []), ...(jump ? [over] : [])],
      quiet: man || jump ? 0 : s.quiet + 1,
    };
    // A new king stops.
    return jump && !crowned && moves(after).length ? after : { ...after, next: 1 - seat, mid: -1 };
  },
  turn: (s) => (rules.result(s) ? [] : [s.next]),
  result(s) {
    if (!moves(s).length) return { win: [1 - s.next] };
    return s.quiet >= MOST_QUIET ? { win: [], text: "Draw: 40 moves each with nothing jumped" } : null;
  },
};

export const from = (cells: string, next = 0): Checkers => ({ cells, next, mid: -1, path: [], gone: [], quiet: 0 });
export const owner = (c: string) => (c === "." ? -1 : c.toLowerCase() === "a" ? 0 : 1);

/** Every move that's allowed: only jumps, if there are any. */
export function moves(s: Checkers): CheckersMove[] {
  const steps: CheckersMove[] = [];
  const jumps: CheckersMove[] = [];
  for (let at = 0; at < 64; at++) {
    const c = s.cells[at];
    if (owner(c) !== s.next || (s.mid !== -1 && s.mid !== at)) continue;
    const ahead = s.next ? 1 : -1;
    for (const dy of c === c.toUpperCase() ? [ahead, -ahead] : [ahead])
      for (const dx of [-1, 1]) {
        const x = at % 8;
        const y = at >> 3;
        const cell = (n: number) => (x + dx * n < 0 || x + dx * n > 7 ? undefined : s.cells[(y + dy * n) * 8 + x + dx * n]);
        if (cell(1) === ".") steps.push([at, at + dy * 8 + dx]);
        else if (cell(1) && owner(cell(1)!) === 1 - s.next && cell(2) === ".") jumps.push([at, at + (dy * 8 + dx) * 2]);
      }
  }
  return jumps.length || s.mid !== -1 ? jumps : steps;
}
