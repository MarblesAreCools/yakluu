// Games as pure functions: the same start and moves give the same game on every computer.

/** How a game began: move 0. */
export interface Start {
  /** Which game (its id in list.ts). */
  g: string;
  seed: number;
  /** Public keys, in the order they sit: seat 0 goes first. */
  players: string[];
  opt: Options;
}
export type Options = Record<string, string | number | boolean>;

export interface Setup {
  seed: number;
  players: number;
  opt: Options;
}

/** `win`: the seats that won; nobody is a draw. */
export interface Result {
  win: number[];
  /** Said instead of "You won" and "Draw". */
  text?: string;
  /** The seat that gave up. */
  quit?: number;
}

export interface Rules<S, M> {
  setup(g: Setup): S;
  /** The game after `seat` does `m`, or null if that isn't allowed now. Never changes `s`,
      and `m` can be anything: it comes from another computer. When several may move at
      once, the order they do it in must not matter. */
  act(s: S, seat: number, m: M): S | null;
  /** Who may move now. Nobody once it's over. */
  turn(s: S): number[];
  /** Null while it's going on. */
  result(s: S): Result | null;
}

export interface Move {
  seat: number;
  /** Counts each player's own moves, from 1. */
  n: number;
  data: string;
}

export interface Played<S> {
  state: S;
  result: Result | null;
  turn: number[];
  /** Moves that count so far; the rest wait for one that hasn't come. */
  used: number;
}

/** What a player of a game for two can do at any time. */
export const QUIT = "quit";

/** Plays every move again: each time, the lowest seat whose next move is allowed goes. */
export function replay<S, M>(rules: Rules<S, M>, setup: Setup, moves: Move[]): Played<S> {
  const queues: unknown[][] = Array.from({ length: setup.players }, () => []);
  for (const m of moves) if (queues[m.seat] && m.n >= 1) queues[m.seat][m.n - 1] = parse(m.data);
  const at = queues.map(() => 0);
  let state = rules.setup(setup);
  let used = 0;
  let quit: number | undefined;
  for (;;) {
    if (rules.result(state)) break;
    let moved = false;
    for (let seat = 0; seat < queues.length && !moved; seat++) {
      const m = queues[seat][at[seat]];
      if (m === undefined || (m === QUIT && setup.players === 2)) continue;
      const next = attempt(rules, state, seat, m as M);
      if (next === null) continue;
      state = next;
      at[seat]++;
      used++;
      moved = true;
    }
    if (moved) continue;
    // Only once everything before it has been played.
    if (setup.players === 2) quit = queues.findIndex((q, seat) => q[at[seat]] === QUIT);
    break;
  }
  if (quit !== undefined && quit >= 0) return { state, result: { win: [1 - quit], quit }, turn: [], used: used + 1 };
  return { state, result: rules.result(state), turn: rules.turn(state), used };
}

/** Null if it's not allowed, or makes no sense at all. */
export function attempt<S, M>(rules: Rules<S, M>, s: S, seat: number, m: M): S | null {
  try {
    return rules.act(s, seat, m);
  } catch {
    return null;
  }
}

function parse(data: string): unknown {
  try {
    return JSON.parse(data) ?? undefined;
  } catch {
    return undefined;
  }
}

/** Null if it isn't one. */
export function parseStart(data: string | null | undefined): Start | null {
  const s = parse(data ?? "") as Start | undefined;
  if (typeof s !== "object" || typeof s.g !== "string" || !Number.isSafeInteger(s.seed)) return null;
  const p = s.players;
  if (!Array.isArray(p) || !p.length || p.length > 10 || new Set(p).size !== p.length || p.some((k) => typeof k !== "string")) return null;
  const opt = s.opt ?? {};
  if (typeof opt !== "object" || Object.values(opt).some((v) => !["string", "number", "boolean"].includes(typeof v))) return null;
  return { g: s.g, seed: s.seed, players: p, opt };
}

/** Numbers from 0 to 1, always the same ones for a seed (mulberry32). `salt` starts another row of them. */
export function rng(seed: number, salt: string | number = 0): () => number {
  let a = seed | 0;
  for (const c of String(salt)) a = Math.imul(a ^ c.charCodeAt(0), 0x01000193);
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function shuffled<T>(list: readonly T[], r: () => number): T[] {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(r() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

/** A whole number from 0 up to, not including, `n`. */
export const isIndex = (x: unknown, n: number): x is number => Number.isInteger(x) && (x as number) >= 0 && (x as number) < n;
