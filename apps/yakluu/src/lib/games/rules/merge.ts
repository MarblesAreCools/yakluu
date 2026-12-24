// The sliding tiles of Merge Race. Each plays alone; who won is up to best.ts.
import { rng } from "../engine.ts";

export const SIDE = 4;
export interface Tile {
  id: number;
  v: number;
  /** From the top left, row by row. */
  at: number;
}
export interface Run {
  tiles: Tile[];
  /** Those the last slide joined into others, where they went. */
  gone: Tile[];
  score: number;
  /** Tiles so far: the next one's number. */
  drops: number;
}
/** Left, up, right, down. */
export type Way = 0 | 1 | 2 | 3;

/** The nth new tile's luck is the same for everyone, wherever they have room. */
function drop(r: Run, seed: number): Run {
  const free = Array.from({ length: SIDE * SIDE }, (_, i) => i).filter((i) => !r.tiles.some((t) => t.at === i));
  const luck = rng(seed, `tile${r.drops}`);
  const v = luck() < 0.9 ? 2 : 4;
  const at = free[Math.floor(luck() * free.length)];
  return { ...r, tiles: [...r.tiles, { id: r.drops, v, at }], drops: r.drops + 1 };
}

export const begin = (seed: number): Run => drop(drop({ tiles: [], gone: [], score: 0, drops: 0 }, seed), seed);

/** The run after a slide, or null if nothing would move. */
export function slide(r: Run, way: Way, seed: number): Run | null {
  const n = joined(r, way);
  return n && drop(n, seed);
}

export const stuck = (r: Run) => ([0, 1, 2, 3] as Way[]).every((way) => !joined(r, way));

function joined(r: Run, way: Way): Run | null {
  const tiles: Tile[] = [];
  const gone: Tile[] = [];
  let score = r.score;
  for (let line = 0; line < SIDE; line++) {
    // This line's cells, the one everything slides to first.
    const cells = Array.from({ length: SIDE }, (_, i) => (way === 0 || way === 1 ? i : SIDE - 1 - i)).map((i) => (way % 2 ? i * SIDE + line : line * SIDE + i));
    let put = 0;
    let open: Tile | null = null;
    for (const cell of cells) {
      const t = r.tiles.find((x) => x.at === cell);
      if (!t) continue;
      if (open?.v === t.v) {
        open.v *= 2;
        score += open.v;
        gone.push({ ...t, at: open.at });
        open = null;
      } else {
        open = { ...t, at: cells[put++] };
        tiles.push(open);
      }
    }
  }
  const still = !gone.length && tiles.every((t) => r.tiles.some((x) => x.id === t.id && x.at === t.at));
  return still ? null : { ...r, tiles, gone, score };
}
