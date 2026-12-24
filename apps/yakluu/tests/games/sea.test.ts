import { test } from "node:test";
import assert from "node:assert/strict";
import { cellsOf, fits, rules, SHIPS, sunk, type Fleet } from "../../src/lib/games/rules/sea.ts";
import { playOut, setup } from "./helpers.ts";

const rows: Fleet = SHIPS.map((_, i) => [i * 10, 0]);
const cols: Fleet = SHIPS.map((_, i) => [i, 1]);

test("whole games", () => {
  for (let seed = 0; seed < 40; seed++)
    playOut(rules, setup(seed), (s, seat, r) => {
      if (s.ships[seat]) return Math.floor(r() * 100);
      return SHIPS.map(() => [Math.floor(r() * 100), Math.floor(r() * 2)]) as Fleet;
    });
});

test("where ships fit", () => {
  assert.deepEqual(cellsOf(3, [4, 1]), [4, 14, 24]);
  assert.deepEqual(cellsOf(3, [7, 0]), [7, 8, 9]);
  assert.equal(cellsOf(3, [8, 0]), null, "over the edge");
  assert.equal(cellsOf(2, [90, 1]), null);
  assert.ok(fits(rows) && fits(cols));
  assert.ok(!fits(rows.slice(1)));
  assert.ok(!fits([[0, 0], [4, 0], [20, 0], [30, 0], [40, 0]]), "on top of each other");
  for (const bad of [null, 5, {}, [[0, 0]], [[0, 2], [10, 0], [20, 0], [30, 0], [40, 0]], [[0], [10], [20], [30], [40]], [...rows, [50, 0]]]) assert.ok(!fits(bad), JSON.stringify(bad));
});

test("both place at once, a hit shoots again, all hit wins", () => {
  let s = rules.setup(setup(1));
  assert.deepEqual(rules.turn(s), [0, 1]);
  s = rules.act(s, 1, cols)!;
  assert.deepEqual(rules.turn(s), [0]);
  assert.equal(rules.act(s, 1, cols), null, "only once");
  assert.equal(rules.act(s, 1, 5), null, "not yet");
  s = rules.act(s, 0, rows)!;
  assert.deepEqual(rules.turn(s), [0]);
  s = rules.act(s, 0, 99)!;
  assert.deepEqual(rules.turn(s), [1]);
  s = rules.act(s, 1, 0)!;
  assert.deepEqual(rules.turn(s), [1], "hit");
  assert.equal(rules.act(s, 1, 0), null, "twice the same");
  for (const c of [1, 2, 3]) s = rules.act(s, 1, c)!;
  assert.deepEqual(sunk(s, 0), []);
  s = rules.act(s, 1, 4)!;
  assert.deepEqual(sunk(s, 0), [0]);
  for (let i = 1; i < SHIPS.length; i++) for (let k = 0; k < SHIPS[i]; k++) s = rules.act(s, 1, i * 10 + k)!;
  assert.deepEqual(rules.result(s), { win: [1] });
  assert.equal(rules.act(s, 1, 98), null);
});
