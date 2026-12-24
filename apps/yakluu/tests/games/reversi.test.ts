import { test } from "node:test";
import assert from "node:assert/strict";
import { flips, rules, score, type Reversi } from "../../src/lib/games/rules/reversi.ts";
import { playOut, setup } from "./helpers.ts";

const row = (s: string) => [...s].map((c) => (c === "." ? -1 : Number(c)));
const put = (top: string, next = 0): Reversi => ({ ...rules.setup(setup(1)), cells: row(top.padEnd(64, ".")), next });

test("whole games", () => {
  let passes = 0;
  for (let seed = 0; seed < 60; seed++) {
    const s = playOut(rules, setup(seed), (s, seat, r) => {
      if (s.passed) passes++;
      const all = s.cells.map((_, i) => i).filter((i) => flips(s.cells, seat, i).length);
      return all[Math.floor(r() * all.length)];
    });
    const [a, b] = score(s);
    assert.deepEqual(rules.result(s)!.win, a > b ? [0] : b > a ? [1] : []);
    for (const seat of [0, 1]) assert.ok(s.cells.every((_, i) => !flips(s.cells, seat, i).length));
  }
  assert.ok(passes > 0);
});

test("four ways to begin, and it flips", () => {
  const s = rules.setup(setup(1));
  assert.deepEqual(s.cells.map((_, i) => i).filter((i) => flips(s.cells, 0, i).length), [19, 26, 37, 44]);
  assert.equal(rules.act(s, 0, 0), null);
  assert.equal(rules.act(s, 0, 27), null);
  const t = rules.act(s, 0, 19)!;
  assert.deepEqual(t.flipped, [27]);
  assert.deepEqual(score(t), [4, 1]);
  assert.deepEqual(rules.turn(t), [1]);
});

test("someone who can't move is passed over", () => {
  // Seat 0 takes on the left; seat 1 has nowhere to go; seat 0 can go on.
  const s = rules.act(put(".10.....01"), 0, 0)!;
  assert.ok(s.passed);
  assert.deepEqual(rules.turn(s), [0]);
});

test("nobody can move: the most discs win, before the board is full", () => {
  const s = rules.act(put(".10"), 0, 0)!;
  assert.deepEqual(rules.turn(s), []);
  assert.deepEqual(rules.result(s), { win: [0] });
});
