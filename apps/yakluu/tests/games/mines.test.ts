import { test } from "node:test";
import assert from "node:assert/strict";
import { rng } from "../../src/lib/games/engine.ts";
import { around, begin, cleared, field, flag, near, open, type Dig, type Field } from "../../src/lib/games/rules/mines.ts";

/** "*" is a mine. */
const drawn = (...rows: string[]): Field => ({ w: rows[0].length, h: rows.length, mines: [...rows.join("")].map((c) => c === "*"), start: 0 });
const opened = (d: Dig) => d.open.flatMap((o, i) => (o ? [i] : []));

test("the same field for everyone, and a start that opens an area", () => {
  for (const [level, w, h, n] of [["easy", 9, 9, 10], ["medium", 12, 14, 28], ["hard", 16, 18, 58]] as const)
    for (let seed = 0; seed < 40; seed++) {
      const f = field(seed, level);
      assert.deepEqual(field(seed, level), f);
      assert.deepEqual([f.w, f.h, f.mines.filter(Boolean).length, f.mines.length], [w, h, n, w * h]);
      const d = open(f, begin(f), f.start)!;
      assert.equal(d.hits, 0);
      assert.ok(opened(d).length >= 9);
    }
  assert.notDeepEqual(field(1, "easy"), field(2, "easy"));
  assert.equal(field(1, "x").w, 9);
});

test("neighbors", () => {
  const f = drawn("...", "...", "...");
  assert.deepEqual(around(f, 4), [0, 1, 2, 3, 5, 6, 7, 8]);
  assert.deepEqual(around(f, 0), [1, 3, 4]);
  assert.deepEqual(around(f, 5), [1, 2, 4, 7, 8]);
});

test("an empty one opens all around it, up to the numbers, but no flags", () => {
  const f = drawn("....*", ".....", ".....");
  assert.deepEqual(opened(open(f, begin(f), 0)!), [0, 1, 2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
  const d = open(f, flag(begin(f), 10)!, 0)!;
  assert.ok(!d.open[10] && d.flags[10]);
  assert.deepEqual(opened(open(f, begin(f), 3)!), [3]);
  assert.equal(open(f, d, 10), null, "a flag must go first");
});

test("a mine costs, stays marked, and you go on", () => {
  const f = drawn("*..", "...", "..*");
  const d = open(f, begin(f), 0)!;
  assert.equal(d.hits, 1);
  assert.ok(d.open[0]);
  assert.equal(open(f, d, 0), null, "once is enough");
  assert.equal(flag(d, 0), null);
});

test("a number with enough flags opens the rest around it", () => {
  const f = drawn("*..", "...", "..*");
  let d = open(f, begin(f), 1)!;
  assert.equal(open(f, d, 1), null, "no flags yet");
  d = open(f, flag(d, 0)!, 1)!;
  assert.deepEqual([opened(d), d.hits], [[1, 2, 3, 4, 5], 0]);
  // A mine that was hit counts like a flag; a wrong flag costs.
  assert.deepEqual(opened(open(f, open(f, open(f, begin(f), 0)!, 1)!, 1)!), [0, 1, 2, 3, 4, 5]);
  assert.equal(open(f, flag(open(f, begin(f), 1)!, 3)!, 1)!.hits, 1);
});

test("always possible to finish, whatever's tapped", () => {
  for (let seed = 0; seed < 30; seed++) {
    const f = field(seed, "medium");
    const r = rng(seed);
    let d = open(f, begin(f), f.start)!;
    for (let i = 0; i < 20_000 && !cleared(f, d); i++) {
      const at = Math.floor(r() * f.mines.length);
      d = (r() < 0.2 ? flag(d, at) : open(f, d, at)) ?? d;
    }
    assert.ok(cleared(f, d));
    assert.equal(d.hits, d.open.filter((o, i) => o && f.mines[i]).length);
  }
});
