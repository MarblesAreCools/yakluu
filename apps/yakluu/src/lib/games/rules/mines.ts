// The field of Mine Race. Each plays alone; who won is up to best.ts.
import { rng, shuffled } from "../engine.ts";

export interface Field {
  w: number;
  h: number;
  mines: boolean[];
  /** Where everyone begins: no mine there or next to it. */
  start: number;
}
/** How far someone's got. */
export interface Dig {
  open: boolean[];
  flags: boolean[];
  /** Mines hit. */
  hits: number;
}

/** Width, height, mines. */
const LEVELS = new Map<unknown, [number, number, number]>([["easy", [9, 9, 10]], ["medium", [12, 14, 28]], ["hard", [16, 18, 58]]]);

export function field(seed: number, level: unknown): Field {
  const [w, h, n] = LEVELS.get(level) ?? LEVELS.get("easy")!;
  const r = rng(seed, "field");
  const f: Field = { w, h, mines: Array(w * h).fill(false), start: (1 + Math.floor(r() * (h - 2))) * w + 1 + Math.floor(r() * (w - 2)) };
  const free = f.mines.map((_, i) => i).filter((i) => i !== f.start && !around(f, f.start).includes(i));
  for (const i of shuffled(free, r).slice(0, n)) f.mines[i] = true;
  return f;
}

export function around({ w, h }: Field, at: number): number[] {
  const [x, y] = [at % w, Math.floor(at / w)];
  const out: number[] = [];
  for (let b = Math.max(0, y - 1); b <= Math.min(h - 1, y + 1); b++)
    for (let a = Math.max(0, x - 1); a <= Math.min(w - 1, x + 1); a++) if (a !== x || b !== y) out.push(b * w + a);
  return out;
}

/** How many mines are next to it. */
export const near = (f: Field, at: number) => around(f, at).filter((i) => f.mines[i]).length;

export const begin = (f: Field): Dig => ({ open: f.mines.map(() => false), flags: f.mines.map(() => false), hits: 0 });
export const cleared = (f: Field, d: Dig) => f.mines.every((mine, i) => mine || d.open[i]);

/** Puts a flag or takes it away; null where there's nothing to mark. */
export const flag = (d: Dig, at: number): Dig | null => (d.open[at] ? null : { ...d, flags: d.flags.map((x, i) => (i === at ? !x : x)) });

/** Opens one; or all around a number that has its flags. Null if that changes nothing. */
export function open(f: Field, d: Dig, at: number): Dig | null {
  let todo = [at];
  if (d.open[at]) {
    const next = around(f, at);
    // A mine that was hit is as good as a flag.
    const known = next.filter((i) => d.flags[i] || (d.open[i] && f.mines[i])).length;
    todo = !f.mines[at] && known === near(f, at) ? next : [];
  }
  todo = todo.filter((i) => !d.open[i] && !d.flags[i]);
  if (!todo.length) return null;
  const n: Dig = { ...d, open: [...d.open] };
  for (let i = todo.pop(); i !== undefined; i = todo.pop()) {
    if (n.open[i] || n.flags[i]) continue;
    n.open[i] = true;
    if (f.mines[i]) n.hits++;
    else if (near(f, i) === 0) todo.push(...around(f, i));
  }
  return n;
}
