import { test } from "node:test";
import assert from "node:assert/strict";
import { parseStart, replay, rng, shuffled, type Move, type Rules } from "../../src/lib/games/engine.ts";
import { rules as four, type FourMove } from "../../src/lib/games/rules/four.ts";
import { playOut, setup } from "./helpers.ts";

test("the same seed gives the same luck everywhere", () => {
  assert.deepEqual(shuffled([1, 2, 3, 4, 5, 6, 7, 8], rng(7)), shuffled([1, 2, 3, 4, 5, 6, 7, 8], rng(7)));
  assert.notDeepEqual(shuffled([1, 2, 3, 4, 5, 6, 7, 8], rng(7)), shuffled([1, 2, 3, 4, 5, 6, 7, 8], rng(8)));
});

test("a move that came early waits for the ones before it", () => {
  const mv = (seat: number, n: number, c: number): Move => ({ seat, n, data: JSON.stringify(c) });
  // Seat 1's answer is here, seat 0's opening isn't yet.
  assert.equal(replay(four, setup(1), [mv(1, 1, 3)]).used, 0);
  const all = replay(four, setup(1), [mv(1, 1, 3), mv(0, 1, 3)]);
  assert.equal(all.used, 2);
  // One with a gap before it waits as well.
  assert.equal(replay(four, setup(1), [mv(0, 2, 3)]).used, 0);
});

test("rules that throw refuse", () => {
  const bad: Rules<number, unknown> = { setup: () => 0, act: () => { throw new Error("no"); }, turn: () => [0], result: () => null };
  assert.equal(replay(bad, setup(1), [{ seat: 0, n: 1, data: "1" }]).used, 0);
});

test("giving up ends it", () => {
  const r = replay(four, setup(1), [{ seat: 0, n: 1, data: "3" }, { seat: 1, n: 1, data: '"quit"' }]);
  assert.deepEqual(r.result, { win: [0], quit: 1 });
  assert.deepEqual(r.turn, []);
});

test("a start from another app is checked", () => {
  const ok = { g: "four", seed: 5, players: ["aa", "bb"], opt: { size: 7 } };
  assert.deepEqual(parseStart(JSON.stringify(ok)), ok);
  for (const bad of ["", "null", "[]", '{"g":"four"}', { ...ok, seed: "x" }, { ...ok, players: ["aa", "aa"] }, { ...ok, players: [] },
    { ...ok, players: [1, 2] }, { ...ok, opt: { x: {} } }, { ...ok, g: 5 }])
    assert.equal(parseStart(typeof bad === "string" ? bad : JSON.stringify(bad)), null, JSON.stringify(bad));
});

test("four in a row", () => {
  for (let i = 0; i < 40; i++) playOut<ReturnType<typeof four.setup>, FourMove>(four, setup(i), (_s, _p, r) => Math.floor(r() * 7));
});
