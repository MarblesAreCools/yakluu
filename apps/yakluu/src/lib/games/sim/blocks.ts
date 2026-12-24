// One player's board in Block Battle. Everyone runs their own; only cleared lines travel.
import { rng, shuffled } from "../engine.ts";

export const W = 10;
export const H = 20;
/** Each piece's cells in its box, in each of its four turns. */
const SHAPES: number[][][][] = [
  "....|####|....|....", "##|##", ".#.|###|...", ".##|##.|...", "##.|.##|...", "#..|###|...", "..#|###|...",
].map((s) => {
  let rows = s.split("|").map((r) => [...r].map((c) => c === "#"));
  const turns: number[][][] = [];
  for (let t = 0; t < 4; t++) {
    turns.push(rows.flatMap((r, y) => r.flatMap((on, x) => (on ? [[x, y]] : []))));
    rows = rows.map((_, y) => rows.map((r) => r[y]).reverse());
  }
  return turns;
});

export interface Pile {
  seed: number;
  /** Row by row from the top: 0 is empty, 1–7 a piece's color, 8 a row that was sent. */
  cells: number[];
  piece: number;
  turn: number;
  x: number;
  y: number;
  /** Pieces landed so far. */
  n: number;
  held: number | null;
  /** Swapped already since the last one landed. */
  swapped: boolean;
  /** Rows on their way from the others. */
  due: number;
  lines: number;
  out: boolean;
}

/** Piece number `i`: all seven come before one comes again. The same for everybody. */
export function pieceAt(seed: number, i: number): number {
  return shuffled([0, 1, 2, 3, 4, 5, 6], rng(seed, `bag${Math.floor(i / 7)}`))[i % 7];
}
/** The next ones: a held piece doesn't change the order. */
export const upcoming = (g: Pile, k: number) => Array.from({ length: k }, (_, i) => pieceAt(g.seed, g.n + 1 + i + (g.held === null ? 0 : 1)));

export const shape = (piece: number, turn: number) => SHAPES[piece][turn];
export const at = (g: Pile): number[][] => SHAPES[g.piece][g.turn].map(([x, y]) => [x + g.x, y + g.y]);
const fits = (g: Pile) => at(g).every(([x, y]) => x >= 0 && x < W && y < H && (y < 0 || !g.cells[y * W + x]));

function enter(g: Pile, piece: number): Pile {
  const next = { ...g, piece, turn: 0, x: piece === 1 ? 4 : 3, y: piece === 0 ? -1 : 0 };
  return fits(next) ? next : { ...next, out: true };
}

export function begin(seed: number): Pile {
  const g: Pile = { seed, cells: Array(W * H).fill(0), piece: 0, turn: 0, x: 0, y: 0, n: 0, held: null, swapped: false, due: 0, lines: 0, out: false };
  return enter(g, pieceAt(seed, 0));
}

/** Milliseconds a piece takes to fall a row: faster with every piece. */
export const pace = (g: Pile) => Math.max(90, 760 - g.n * 7);

const moved = (g: Pile, by: Partial<Pile>): Pile => {
  const next = { ...g, ...by };
  return !g.out && fits(next) ? next : g;
};
export const move = (g: Pile, dx: number) => moved(g, { x: g.x + dx });

/** Turns it, stepping aside if something's in the way. */
export function turn(g: Pile, by: 1 | -1): Pile {
  const t = (g.turn + by + 4) % 4;
  for (const [dx, dy] of [[0, 0], [-1, 0], [1, 0], [0, -1], [-1, -1], [1, -1], [-2, 0], [2, 0], [0, -2]]) {
    const next = moved(g, { turn: t, x: g.x + dx, y: g.y + dy });
    if (next !== g) return next;
  }
  return g;
}

export function hold(g: Pile): Pile {
  if (g.swapped || g.out) return g;
  const next = g.held ?? pieceAt(g.seed, g.n + 1);
  return { ...enter({ ...g, held: g.piece }, next), swapped: true };
}

export interface Step {
  g: Pile;
  /** It landed. */
  landed: boolean;
  lines: number;
}

/** A row down, or it lands. */
export function fall(g: Pile): Step {
  const next = moved(g, { y: g.y + 1 });
  return next !== g || g.out ? { g: next, landed: false, lines: 0 } : land(g);
}

export function lowest(g: Pile): Pile {
  let next = g;
  for (;;) {
    const down = moved(next, { y: next.y + 1 });
    if (down === next) return next;
    next = down;
  }
}
export const drop = (g: Pile): Step => (g.out ? { g, landed: false, lines: 0 } : land(lowest(g)));

function land(g: Pile): Step {
  const cells = [...g.cells];
  let above = false;
  for (const [x, y] of at(g)) {
    if (y < 0) above = true;
    else cells[y * W + x] = g.piece + 1;
  }
  let rows = Array.from({ length: H }, (_, y) => cells.slice(y * W, y * W + W)).filter((r) => r.includes(0));
  const lines = H - rows.length;
  rows = [...Array.from({ length: lines }, () => Array(W).fill(0)), ...rows];
  // Clearing lines takes away what's on its way; the rest comes now.
  const due = Math.max(0, g.due - sent(lines));
  const r = rng(g.seed ^ g.n, "gap");
  const gap = Math.floor(r() * W);
  const up = lines ? 0 : Math.min(due, 8);
  const pushed = rows.slice(0, up).some((row) => row.some(Boolean));
  rows = [...rows.slice(up), ...Array.from({ length: up }, () => Array.from({ length: W }, (_, x) => (x === gap ? 0 : 8)))];
  const n = g.n + 1;
  // A held piece took one from the row ahead of time.
  const next = enter({ ...g, cells: rows.flat(), n, due: due - up, lines: g.lines + lines, swapped: false }, pieceAt(g.seed, n + (g.held === null ? 0 : 1)));
  return { g: { ...next, out: next.out || above || pushed }, landed: true, lines };
}

/** Rows the others get for `lines` at once. */
export const sent = (lines: number) => [0, 0, 1, 2, 4][lines] ?? 0;
