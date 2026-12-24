// One round of Snake Duel. Seat 0's computer runs it and tells the others.
import { rng } from "../engine.ts";

export const SIZE = 22;
/** Up, right, down, left. */
export type Dir = 0 | 1 | 2 | 3;
export type Cell = [number, number];
export interface Snake {
  /** The head first. */
  body: Cell[];
  dir: Dir;
  alive: boolean;
}
export interface Field {
  seed: number;
  t: number;
  snakes: Snake[];
  food: Cell[];
}

const WAYS: Cell[] = [[0, -1], [1, 0], [0, 1], [-1, 0]];
export const step = ([x, y]: Cell, d: Dir): Cell => [x + WAYS[d][0], y + WAYS[d][1]];
const same = (a: Cell, b: Cell) => a[0] === b[0] && a[1] === b[1];

/** Milliseconds to the next step: a bit faster all the time. */
export const pace = (t: number) => Math.max(75, 140 - t * 0.22);

export function begin(seed: number, players: number): Field {
  const far = SIZE - 5;
  const spots: [Cell, Dir][] = [[[4, 5], 1], [[far, far - 1], 3], [[far, 4], 2], [[4, far], 0]];
  const snakes = spots.slice(0, players).map(([head, dir]): Snake => {
    const back = ((dir + 2) % 4) as Dir;
    const two = step(head, back);
    return { body: [head, two, step(two, back)], dir, alive: true };
  });
  return feed({ seed, t: 0, snakes, food: [] });
}

/** Keeps as many apples out as there are players. */
function feed(g: Field): Field {
  const food = [...g.food];
  const r = rng(g.seed, `food${g.t}`);
  for (let tries = 0; food.length < g.snakes.length && tries < 200; tries++) {
    const c: Cell = [Math.floor(r() * SIZE), Math.floor(r() * SIZE)];
    if (!food.some((f) => same(f, c)) && !g.snakes.some((s) => s.body.some((b) => same(b, c)))) food.push(c);
  }
  return { ...g, food };
}

/** Everyone moves at once. `turns`: where each wants to go now. Those who are out stay where they hit. */
export function tick(g: Field, turns: (Dir | null)[]): Field {
  const moved = g.snakes.map((s, i) => {
    if (!s.alive) return { s, ate: null };
    const want = turns[i];
    const dir = want === null || want === undefined || (want + 2) % 4 === s.dir ? s.dir : want;
    const head = step(s.body[0], dir);
    const ate = g.food.find((f) => same(f, head)) ?? null;
    return { s: { ...s, dir, body: [head, ...(ate ? s.body : s.body.slice(0, -1))] }, ate };
  });
  const all = moved.map((m) => m.s);
  const snakes = all.map((s, i) => {
    if (!s.alive) return s;
    const [x, y] = s.body[0];
    const hit = x < 0 || y < 0 || x >= SIZE || y >= SIZE || all.some((o, j) => o.body.some((b, k) => (i !== j || k > 0) && same(b, s.body[0])));
    return hit ? { ...s, alive: false } : s;
  });
  const eaten = moved.flatMap((m) => (m.ate ? [m.ate] : []));
  return feed({ ...g, t: g.t + 1, snakes, food: g.food.filter((f) => !eaten.includes(f)) });
}

const alive = (g: Field) => g.snakes.flatMap((s, i) => (s.alive ? [i] : []));
export const over = (g: Field) => alive(g).length < 2;
export const winner = (g: Field) => alive(g)[0] ?? -1;

/** Small enough to send at every step: a head, and which way each next bit lies. */
export function pack(g: Field) {
  const s = g.snakes.map(({ body, dir, alive }) => {
    const way = body.slice(1).map((c, i) => WAYS.findIndex((_, d) => same(step(body[i], d as Dir), c)));
    return `${body[0]},${dir},${alive ? 1 : 0}:${way.join("")}`;
  });
  return { e: g.seed, t: g.t, s, f: g.food };
}

export function unpack(x: unknown): Field | null {
  try {
    const p = x as ReturnType<typeof pack>;
    const n = (v: unknown, most: number) => {
      if (!Number.isInteger(v) || (v as number) < -1 || (v as number) > most) throw 0;
      return v as number;
    };
    const snakes = p.s.slice(0, 4).map((text): Snake => {
      const [, a, b, dir, live, way] = /^(-?\d+),(-?\d+),([0-3]),([01]):([0-3]*)$/.exec(text)!;
      const body: Cell[] = [[n(+a, SIZE), n(+b, SIZE)]];
      for (const d of way) body.push(step(body.at(-1)!, +d as Dir));
      return { body, dir: +dir as Dir, alive: live === "1" };
    });
    if (!Number.isInteger(p.e)) return null;
    return { seed: p.e, t: n(p.t, 1e6), snakes, food: p.f.slice(0, 8).map(([a, b]) => [n(a, SIZE), n(b, SIZE)]) };
  } catch {
    return null;
  }
}
