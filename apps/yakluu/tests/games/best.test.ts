import { test } from "node:test";
import assert from "node:assert/strict";
import { ahead, ranking, rules, score, type Best, type BestMove } from "../../src/lib/games/rules/best.ts";
import { playOut, setup } from "./helpers.ts";

const done = (...list: BestMove[]) => list.reduce((s, m, seat) => rules.act(s, seat, m)!, rules.setup(setup(1, Math.max(2, list.length))));

test("the best score wins, equal ones share it", () => {
  assert.deepEqual(rules.result(done({ score: 5 }, { score: 7 }, { score: 6 })), { win: [1] });
  assert.deepEqual(rules.result(done({ score: -5 }, { score: -7 }, { score: -5 })), { win: [0, 2] });
  assert.deepEqual(rules.turn(done({ score: 5 }, { score: 7 })), []);
});

test("once each, in any order", () => {
  const s = rules.act(rules.setup(setup(1, 3)), 2, { score: 4 })!;
  assert.deepEqual(rules.turn(s), [0, 1]);
  assert.equal(rules.act(s, 2, { score: 9 }), null);
  assert.equal(rules.result(s), null);
});

test("nobody's score shows until all are done", () => {
  const s = rules.act(rules.setup(setup(1, 2)), 1, { score: -231, note: "231 ms" })!;
  assert.deepEqual(score(s), ["…", "✓"]);
  assert.deepEqual(score(rules.act(s, 0, { score: 12 })!), [12, "231 ms"]);
});

test("what's said to those still to go", () => {
  let s = rules.setup(setup(1, 3));
  const names = ["You", "Sofía", "Pablo"];
  assert.equal(ahead(s, names), "");
  s = rules.act(s, 1, { score: 99 })!;
  assert.equal(ahead(s, names), "Sofía has finished. Your turn: beat it!");
  s = rules.act(s, 2, { score: 98 })!;
  assert.equal(ahead(s, names), "Sofía and Pablo have finished. Your turn: beat them!");
});

test("the ranking: equal scores share a place, those not done come last", () => {
  const s = rules.act(rules.act(rules.act(rules.setup(setup(1, 4)), 0, { score: 1 })!, 2, { score: 8 })!, 3, { score: 8 })!;
  assert.deepEqual(ranking(s).map((r) => [r.seat, r.place]), [[2, 1], [3, 1], [0, 3], [1, 0]]);
});

test("nonsense is refused", () => {
  const s = rules.setup(setup(1));
  for (const m of [null, 5, {}, { score: "5" }, { score: null }, { score: Infinity }, { score: NaN }, { score: 1e12 }, { score: 1, note: 5 }, { score: 1, note: "x".repeat(41) }])
    assert.equal(rules.act(s, 0, m as BestMove) ?? null, null, JSON.stringify(m));
});

test("whole games", () => {
  for (let i = 0; i < 30; i++)
    for (const n of [2, 3, 10]) playOut<Best, BestMove>(rules, setup(i, n), (_s, _p, r) => (r() < 0.5 ? { score: -Math.floor(r() * 5) } : { score: 3, note: "ok" }));
});
