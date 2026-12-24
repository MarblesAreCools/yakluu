import { test } from "node:test";
import assert from "node:assert/strict";
import { rules, score, type Rps, type RpsMove } from "../../src/lib/games/rules/rps.ts";
import { playOut, setup } from "./helpers.ts";

const [ROCK, PAPER, SCISSORS] = [0, 1, 2];
const round = (s: Rps, a: number, b: number) => rules.act(rules.act(s, 0, a)!, 1, b)!;

test("who beats whom", () => {
  const s = rules.setup(setup(1, 2, { to: 3 }));
  const won = (a: number, b: number) => score(round(s, a, b)).join();
  assert.equal(won(ROCK, SCISSORS), "1,0");
  assert.equal(won(SCISSORS, PAPER), "1,0");
  assert.equal(won(PAPER, ROCK), "1,0");
  assert.equal(won(ROCK, PAPER), "0,1");
  assert.equal(won(ROCK, ROCK), "0,0");
});

test("both choose once a round, in any order", () => {
  const s = rules.setup(setup(1, 2, { to: 3 }));
  assert.deepEqual(rules.turn(s), [0, 1]);
  const one = rules.act(s, 1, ROCK)!;
  assert.deepEqual(rules.turn(one), [0]);
  assert.equal(rules.act(one, 1, PAPER), null, "no second thoughts");
  assert.deepEqual(score(one), [0, 0]);
  assert.deepEqual(rules.act(one, 0, PAPER), round(s, PAPER, ROCK));
});

test("first to so many wins", () => {
  let s = rules.setup(setup(1, 2, { to: 1 }));
  s = round(s, PAPER, PAPER);
  assert.equal(rules.result(s), null);
  s = round(s, PAPER, SCISSORS);
  assert.deepEqual(rules.result(s), { win: [1] });
  assert.equal(rules.act(s, 0, ROCK), null);
});

test("nonsense is refused", () => {
  for (const m of [null, 3, -1, "0", 0.5, [0], {}]) assert.equal(rules.act(rules.setup(setup(1)), 0, m as RpsMove) ?? null, null);
  assert.equal(rules.setup(setup(1, 2, { to: "x" })).to, 3);
});

test("whole games", () => {
  for (let i = 0; i < 30; i++)
    for (const to of [1, 3, 5]) {
      const s = playOut<Rps, RpsMove>(rules, setup(i, 2, { to }), (_s, _p, r) => Math.floor(r() * 3));
      assert.equal(Math.max(...(score(s) as number[])), to);
    }
});
