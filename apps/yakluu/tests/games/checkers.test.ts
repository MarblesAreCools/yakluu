import { test } from "node:test";
import assert from "node:assert/strict";
import { from, moves, rules, type Checkers } from "../../src/lib/games/rules/checkers.ts";
import { playOut, setup } from "./helpers.ts";

/** Pieces by square: a, A are seat 0's man and king; b, B seat 1's. */
function put(pieces: Record<number, string>, next = 0): Checkers {
  const cells = Array(64).fill(".");
  for (const [i, p] of Object.entries(pieces)) cells[Number(i)] = p;
  return from(cells.join(""), next);
}
const at = (row: number, col: number) => row * 8 + col;

test("whole games", () => {
  const ends = new Set<number>();
  for (let seed = 0; seed < 60; seed++) {
    const s = playOut(rules, setup(seed), (s, _, r) => {
      const all = moves(s);
      return all[Math.floor(r() * all.length)];
    });
    ends.add(rules.result(s)!.win.length);
  }
  assert.ok(ends.has(1));
});

test("twelve each, seven first moves, men only go forward", () => {
  const s = rules.setup(setup(1));
  assert.equal(s.cells.replace(/[^a]/g, "").length, 12);
  assert.equal(s.cells.replace(/[^b]/g, "").length, 12);
  assert.equal(moves(s).length, 7);
  const one = put({ [at(4, 3)]: "a", [at(0, 1)]: "b" });
  assert.deepEqual(moves(one).map((m) => m[1]).sort((x, y) => x - y), [at(3, 2), at(3, 4)]);
  assert.equal(rules.act(one, 0, [at(4, 3), at(5, 2)]), null);
  assert.equal(rules.act(one, 1, [at(0, 1), at(1, 0)]), null);
});

test("a jump has to be made, and goes on with the same piece", () => {
  let s = put({ [at(6, 1)]: "a", [at(6, 7)]: "a", [at(5, 2)]: "b", [at(3, 4)]: "b", [at(0, 7)]: "b" });
  assert.deepEqual(moves(s), [[at(6, 1), at(4, 3)]]);
  assert.equal(rules.act(s, 0, [at(6, 7), at(5, 6)]), null);
  s = rules.act(s, 0, [at(6, 1), at(4, 3)])!;
  assert.deepEqual(rules.turn(s), [0], "still going");
  assert.deepEqual(moves(s), [[at(4, 3), at(2, 5)]]);
  s = rules.act(s, 0, [at(4, 3), at(2, 5)])!;
  assert.deepEqual(rules.turn(s), [1]);
  assert.deepEqual(s.path, [at(6, 1), at(4, 3), at(2, 5)]);
  assert.equal(s.cells.replace(/[^b]/g, "").length, 1);
});

test("a man that becomes a king stops there; kings go both ways", () => {
  // From row 0 a king could jump on over (1, 4).
  let s = put({ [at(2, 1)]: "a", [at(1, 2)]: "b", [at(1, 4)]: "b", [at(7, 0)]: "b" });
  s = rules.act(s, 0, [at(2, 1), at(0, 3)])!;
  assert.equal(s.cells[at(0, 3)], "A");
  assert.equal(s.next, 1);
  s = rules.act(s, 1, moves(s)[0])!;
  assert.ok(moves(s).some((m) => m[1] > m[0]), "back down");
});

test("no moves, no pieces: lost", () => {
  const block = put({ [at(1, 0)]: "b", [at(2, 1)]: "a", [at(3, 2)]: "a", [at(7, 6)]: "a" });
  assert.deepEqual(rules.result(rules.act(block, 0, [at(7, 6), at(6, 5)])!), { win: [0] });
  const last = put({ [at(4, 3)]: "a", [at(3, 4)]: "b" });
  assert.deepEqual(rules.result(rules.act(last, 0, [at(4, 3), at(2, 5)])!), { win: [0] });
});

test("40 moves each with only kings walking is a draw", () => {
  let s: Checkers = put({ [at(7, 0)]: "A", [at(0, 7)]: "B", [at(7, 6)]: "a" });
  s = { ...s, quiet: 79 };
  assert.deepEqual(rules.result(rules.act(s, 0, [at(7, 0), at(6, 1)])!)!.win, []);
  assert.equal(rules.act(s, 0, [at(7, 6), at(6, 5)])!.quiet, 0);
});
