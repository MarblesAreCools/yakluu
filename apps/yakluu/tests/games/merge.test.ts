import { test } from "node:test";
import assert from "node:assert/strict";
import { rng } from "../../src/lib/games/engine.ts";
import { begin, slide, stuck, type Run } from "../../src/lib/games/rules/merge.ts";

/** Sixteen numbers, 0 for none, as a run. */
const run = (...cells: number[]): Run => ({ tiles: cells.flatMap((v, at) => (v ? [{ id: at, v, at }] : [])), gone: [], score: 0, drops: 100 });
const cells = (r: Run) => Array.from({ length: 16 }, (_, at) => r.tiles.find((t) => t.at === at)?.v ?? 0);
const o = [0, 0, 0, 0];

/** Without the new tile: it's the one that wasn't there. */
const slid = (r: Run, way: 0 | 1 | 2 | 3) => {
  const n = slide(r, way, 1)!;
  return cells({ ...n, tiles: n.tiles.filter((t) => r.tiles.some((x) => x.id === t.id)) });
};

test("tiles slide and join once", () => {
  const r = run(2, 2, 2, 2, 4, 0, 4, 8, 2, 0, 0, 2, 0, 0, 0, 0);
  assert.deepEqual(slid(r, 0), [4, 4, 0, 0, 8, 8, 0, 0, 4, 0, 0, 0, ...o]);
  assert.deepEqual(slid(r, 2), [0, 0, 4, 4, 0, 0, 8, 8, 0, 0, 0, 4, ...o]);
  assert.deepEqual(slid(run(2, ...o, 0, 0, 0, 2, 0, 0, 0, 4, 0, 0, 0), 1).filter((_, i) => i % 4 === 0), [4, 4, 0, 0]);
  assert.deepEqual(slid(run(2, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, ...o), 3).filter((_, i) => i % 4 === 0), [0, 0, 2, 4]);
  assert.equal(slide(r, 0, 1)!.score, 4 + 4 + 8 + 4);
});

test("a slide that moves nothing isn't one", () => {
  assert.equal(slide(run(2, 4, 0, 0, ...o, ...o, ...o), 0, 1), null);
  assert.ok(slide(run(2, 4, 0, 0, ...o, ...o, ...o), 2, 1));
});

test("stuck", () => {
  assert.ok(stuck(run(2, 4, 2, 4, 4, 2, 4, 2, 2, 4, 2, 4, 4, 2, 4, 2)));
  assert.ok(!stuck(run(2, 4, 2, 4, 4, 2, 4, 2, 2, 4, 2, 4, 4, 2, 4, 4)));
  assert.ok(!stuck(begin(1)));
});

test("the same slides give everyone the same tiles, and none ever overlap", () => {
  for (let seed = 0; seed < 30; seed++) {
    const r = rng(seed);
    let [a, b] = [begin(seed), begin(seed)];
    assert.equal(a.tiles.length, 2);
    while (!stuck(a)) {
      const way = Math.floor(r() * 4) as 0;
      const n = slide(a, way, seed);
      assert.deepEqual(slide(b, way, seed), n);
      if (!n) continue;
      a = b = n;
      assert.equal(new Set(a.tiles.map((t) => t.at)).size, a.tiles.length);
      assert.equal(new Set([...a.tiles, ...a.gone].map((t) => t.id)).size, a.tiles.length + a.gone.length);
    }
    assert.equal(a.tiles.length, 16);
  }
});
