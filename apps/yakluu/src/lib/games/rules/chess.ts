// Chess, all of it. Squares are counted from a8, row by row.
import { isIndex, type Rules } from "../engine.ts";

export type Piece = "q" | "r" | "b" | "n";
/** From, to, and what a pawn becomes on the last row. */
export type ChessMove = [number, number] | [number, number, Piece];
export interface Position {
  /** 64 letters as in FEN: white in capitals, "." is empty. */
  cells: string;
  /** Seat 0 has white. */
  next: number;
  /** Who can still castle, as in FEN. */
  castle: string;
  /** The square a pawn just jumped over, or -1. */
  ep: number;
}
export interface Chess extends Position {
  last: number[];
  taken: string;
  /** Moves since a pawn moved or something was taken. */
  quiet: number;
  /** The positions since then. */
  seen: string[];
  end: "" | "mate" | "stalemate" | "repeat" | "50" | "few";
}

const DRAWS = {
  stalemate: "Draw: no moves left, but no check",
  repeat: "Draw: the same position three times",
  50: "Draw: 50 moves with nothing taken and no pawn moved",
  few: "Draw: too few pieces left to win",
};

export const rules: Rules<Chess, ChessMove> = {
  setup: () => fromFen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -"),
  act(s, seat, m) {
    if (seat !== s.next || s.end || !Array.isArray(m)) return null;
    if (!legal(s).some((x) => x.length === m.length && x.every((v, i) => v === m[i]))) return null;
    const [from, to] = m;
    const p = step(s, m);
    const pawn = s.cells[from].toLowerCase() === "p";
    const took = s.cells[to] !== "." ? s.cells[to] : pawn && to === s.ep ? "Pp"[seat ? 0 : 1] : "";
    const quiet = pawn || took ? 0 : s.quiet + 1;
    const moves = legal(p);
    const seen = [...(quiet ? s.seen : []), keyOf(p, moves)];
    let end: Chess["end"] = "";
    if (!moves.length) end = inCheck(p, p.next) ? "mate" : "stalemate";
    else if (few(p.cells)) end = "few";
    else if (quiet >= 100) end = "50";
    else if (seen.filter((x) => x === seen.at(-1)).length >= 3) end = "repeat";
    return { ...p, last: [from, to], taken: s.taken + took, quiet, seen, end };
  },
  turn: (s) => (s.end ? [] : [s.next]),
  result(s) {
    if (!s.end) return null;
    return s.end === "mate" ? { win: [1 - s.next] } : { win: [], text: DRAWS[s.end] };
  },
};

export function fromFen(fen: string): Chess {
  const [rows, who, castle, ep] = fen.split(" ");
  const p: Position = {
    cells: rows.replaceAll("/", "").replace(/\d/g, (n) => ".".repeat(Number(n))),
    next: who === "w" ? 0 : 1,
    castle: castle.replace("-", ""),
    ep: ep === "-" ? -1 : "abcdefgh".indexOf(ep[0]) + (8 - Number(ep[1])) * 8,
  };
  return { ...p, last: [], taken: "", quiet: 0, seen: [keyOf(p, legal(p))], end: "" };
}

const JUMPS = [[1, 2], [2, 1], [2, -1], [1, -2], [-1, -2], [-2, -1], [-2, 1], [-1, 2]];
const STRAIGHT = [[1, 0], [-1, 0], [0, 1], [0, -1]];
const DIAGONAL = [[1, 1], [1, -1], [-1, 1], [-1, -1]];
const WAYS: Record<string, number[][]> = { n: JUMPS, b: DIAGONAL, r: STRAIGHT, q: [...STRAIGHT, ...DIAGONAL], k: [...STRAIGHT, ...DIAGONAL] };

/** The seat a piece belongs to, or -1. */
export const owner = (c: string) => (c === "." ? -1 : c < "a" ? 0 : 1);
/** The square `dx`, `dy` away, or -1 off the board. */
function off(at: number, dx: number, dy: number): number {
  const x = (at % 8) + dx;
  const y = (at >> 3) + dy;
  return x < 0 || x > 7 || y < 0 || y > 7 ? -1 : y * 8 + x;
}

/** Where a piece that isn't a pawn gets to, up to and with the first one in its way. */
function reach(cells: string, at: number, kind: string): number[] {
  const out: number[] = [];
  for (const [dx, dy] of WAYS[kind])
    for (let to = off(at, dx, dy); to !== -1; to = off(to, dx, dy)) {
      out.push(to);
      if (cells[to] !== "." || kind === "n" || kind === "k") break;
    }
  return out;
}

const letter = (kind: string, seat: number) => (seat ? kind : kind.toUpperCase());
/** `seat` could take on `at`. */
function attacks(cells: string, seat: number, at: number): boolean {
  if ("nbrqk".split("").some((k) => reach(cells, at, k).some((i) => cells[i] === letter(k, seat)))) return true;
  return [-1, 1].some((dx) => cells[off(at, dx, seat ? -1 : 1)] === letter("p", seat));
}
export const kingOf = (p: Position, seat: number) => p.cells.indexOf(letter("k", seat));
export const inCheck = (p: Position, seat: number) => attacks(p.cells, 1 - seat, kingOf(p, seat));

/** Every move that's allowed. */
export function legal(p: Position): ChessMove[] {
  const { cells, next: seat } = p;
  const out: ChessMove[] = [];
  const up = seat ? 1 : -1;
  for (let at = 0; at < 64; at++) {
    if (owner(cells[at]) !== seat) continue;
    const kind = cells[at].toLowerCase();
    if (kind !== "p") {
      for (const to of reach(cells, at, kind)) if (owner(cells[to]) !== seat) out.push([at, to]);
      continue;
    }
    const to: number[] = [];
    const one = off(at, 0, up);
    if (cells[one] === ".") {
      to.push(one);
      const two = off(one, 0, up);
      if (at >> 3 === (seat ? 1 : 6) && cells[two] === ".") to.push(two);
    }
    for (const dx of [-1, 1]) {
      const x = off(at, dx, up);
      if (x !== -1 && (owner(cells[x]) === 1 - seat || x === p.ep)) to.push(x);
    }
    for (const t of to)
      if (t < 8 || t > 55) for (const q of ["q", "r", "b", "n"] as const) out.push([at, t, q]);
      else out.push([at, t]);
  }
  const safe = out.filter((m) => !inCheck(step(p, m), seat));
  // The king goes two squares, none of them attacked, nor the one it's on.
  const home = seat ? 4 : 60;
  const free = (...at: number[]) => at.every((i) => cells[i] === ".");
  const calm = (...at: number[]) => at.every((i) => !attacks(cells, 1 - seat, i));
  if (p.castle.includes(letter("k", seat)) && free(home + 1, home + 2) && calm(home, home + 1, home + 2)) safe.push([home, home + 2]);
  if (p.castle.includes(letter("q", seat)) && free(home - 1, home - 2, home - 3) && calm(home, home - 1, home - 2)) safe.push([home, home - 2]);
  return safe;
}

/** Whose castling ends when something leaves or gets to a corner or a king's square. */
const RIGHTS: Record<number, RegExp> = { 0: /q/, 4: /[kq]/g, 7: /k/, 56: /Q/, 60: /[KQ]/g, 63: /K/ };

/** Makes a move that's known to be possible. */
export function step(p: Position, [from, to, becomes]: ChessMove): Position {
  const cells = [...p.cells];
  const kind = cells[from].toLowerCase();
  cells[to] = becomes ? letter(becomes, p.next) : cells[from];
  cells[from] = ".";
  if (kind === "p" && to === p.ep) cells[to + (p.next ? -8 : 8)] = ".";
  if (kind === "k" && Math.abs(to - from) === 2) {
    const corner = to > from ? to + 1 : to - 2;
    cells[(from + to) / 2] = cells[corner];
    cells[corner] = ".";
  }
  let castle = p.castle;
  for (const at of [from, to]) if (RIGHTS[at]) castle = castle.replace(RIGHTS[at], "");
  const ep = kind === "p" && Math.abs(to - from) === 16 ? (from + to) / 2 : -1;
  return { cells: cells.join(""), next: 1 - p.next, castle, ep };
}

/** The same for two positions with the same moves in them. */
function keyOf(p: Position, moves: ChessMove[]): string {
  const ep = moves.some(([from, to]) => to === p.ep && p.cells[from].toLowerCase() === "p");
  return `${p.cells}${p.next}${p.castle}${ep ? p.ep : ""}`;
}

/** Not even with help could anyone be checkmated. */
function few(cells: string): boolean {
  const rest = [...cells].flatMap((c, i) => (/[.k]/i.test(c) ? [] : [{ kind: c.toLowerCase(), shade: (i + (i >> 3)) % 2 }]));
  if (rest.length <= 1) return rest.every((x) => x.kind === "n" || x.kind === "b");
  return rest.every((x) => x.kind === "b" && x.shade === rest[0].shade);
}

/** "e4". */
export const square = (at: number) => (isIndex(at, 64) ? `${"abcdefgh"[at % 8]}${8 - (at >> 3)}` : "");
