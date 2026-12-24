import { test } from "node:test";
import assert from "node:assert/strict";
import { rules, score, type Mancala } from "../../src/lib/games/rules/mancala.ts";
import { playOut, setup } from "./helpers.ts";

const put = (pits: number[], next = 0): Mancala => ({ ...rules.setup(setup(1)), pits, next });

test("whole games", () => {
  for (let seed = 0; seed < 80; seed++) {
    const s = playOut(rules, setup(seed), (_, __, r) => Math.floor(r() * 6));
    const [a, b] = score(s) as number[];
    assert.equal(a + b, 48);
    assert.deepEqual(rules.result(s)!.win, a > b ? [0] : b > a ? [1] : []);
  }
});

test("sows around, and again if the last one lands in your store", () => {
  let s = rules.act(rules.setup(setup(1)), 0, 2)!;
  assert.deepEqual(s.pits, [4, 4, 0, 5, 5, 5, 1, 4, 4, 4, 4, 4, 4, 0]);
  assert.deepEqual(s.sown, [3, 4, 5, 6]);
  assert.deepEqual(rules.turn(s), [0]);
  assert.equal(rules.act(s, 0, 2), null, "empty");
  assert.equal(rules.act(s, 1, 0), null);
  s = rules.act(s, 0, 5)!;
  assert.deepEqual(rules.turn(s), [1]);
  s = rules.act(s, 1, 0)!;
  assert.deepEqual(s.pits.slice(7), [0, 6, 6, 6, 5, 5, 0]);
});

test("skips their store", () => {
  const s = rules.act(put([0, 1, 0, 0, 0, 8, 0, 1, 1, 1, 1, 1, 1, 7]), 0, 5)!;
  assert.equal(s.pits[13], 7);
  assert.equal(s.sown.at(-1), 0);
});

test("the last one in an empty pit of yours takes what's across", () => {
  const s = rules.act(put([1, 0, 0, 0, 0, 1, 0, 2, 0, 0, 0, 6, 0, 0]), 0, 0)!;
  assert.deepEqual(s.pits, [0, 0, 0, 0, 0, 1, 7, 2, 0, 0, 0, 0, 0, 0]);
  assert.deepEqual([s.took, s.prize], [[1, 11], 7]);
  const none = rules.act(put([1, 0, 0, 0, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0]), 0, 0)!;
  assert.equal(none.pits[1], 1, "nothing across: it stays");
});

test("a side that's empty ends it, and the rest goes to its owner", () => {
  const s = rules.act(put([0, 0, 0, 0, 0, 1, 20, 2, 0, 3, 0, 0, 0, 22]), 0, 5)!;
  assert.deepEqual(s.pits, [0, 0, 0, 0, 0, 0, 21, 0, 0, 0, 0, 0, 0, 27]);
  assert.deepEqual(rules.result(s), { win: [1] });
});
