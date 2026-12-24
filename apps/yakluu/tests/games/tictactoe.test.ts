import { test } from "node:test";
import assert from "node:assert/strict";
import { rules, score, type TicTacToe } from "../../src/lib/games/rules/tictactoe.ts";
import { playOut, setup } from "./helpers.ts";

const start = (kind: string) => rules.setup(setup(1, 2, { kind }));
function play(s: TicTacToe, ...cells: number[]): TicTacToe {
  for (const c of cells) {
    const next = rules.act(s, s.next, c);
    assert.ok(next, `cell ${c}`);
    s = next;
  }
  return s;
}

test("whole games", () => {
  const ends = new Set<string>();
  for (const kind of ["ultimate", "classic"])
    for (let seed = 0; seed < 60; seed++) {
      const s = playOut(rules, setup(seed, 2, { kind }), (_, __, r) => Math.floor(r() * 81));
      const { win } = rules.result(s)!;
      ends.add(kind + win.length);
      if (kind === "classic" || s.line.length) assert.equal(win.length > 0, s.line.length === 3);
      else {
        const [a, b] = score(s);
        assert.deepEqual(win, a > b ? [0] : b > a ? [1] : []);
      }
    }
  assert.ok(ends.has("classic0") && ends.has("ultimate1"));
});

test("classic: three in a row", () => {
  const s = play(start("classic"), 0, 3, 1, 4, 2);
  assert.deepEqual(rules.result(s), { win: [0] });
  assert.deepEqual(s.line, [0, 1, 2]);
  assert.deepEqual(rules.turn(s), []);
  assert.equal(rules.act(s, 1, 8), null);
  assert.equal(rules.act(start("classic"), 0, 9), null);
  assert.equal(rules.act(start("classic"), 1, 0), null);
});

test("nine boards: your cell sends them to a board", () => {
  let s = play(start("ultimate"), 4 * 9 + 2);
  assert.equal(s.must, 2);
  assert.equal(rules.act(s, 1, 4 * 9 + 3), null);
  s = play(s, 2 * 9 + 4);
  assert.equal(s.must, 4);
  assert.equal(rules.act(s, 0, 4 * 9 + 2), null, "taken");
});

test("nine boards: a finished board lets them choose", () => {
  // Seat 0 wins board 0, always answered in the board they're sent to.
  const s = play(start("ultimate"), 0, 1, 9 + 0, 2, 2 * 9 + 0, 3, 3 * 9 + 0, 4, 4 * 9 + 0, 5);
  assert.equal(s.boards[0], 1, "3, 4, 5");
  const t = play(s, 5 * 9 + 0);
  assert.equal(t.must, -1);
  assert.equal(rules.act(t, 1, 6), null, "nobody plays there anymore");
  assert.ok(rules.act(t, 1, 8 * 9 + 8));
  assert.deepEqual(score(t), [0, 1]);
});

test("nine boards: the most boards win if there's no line", () => {
  const base = start("ultimate");
  // One cell is left, and it doesn't make a line of boards.
  const cells = Array(81).fill(-1);
  [0, 0, -1].forEach((v, i) => (cells[8 * 9 + i] = v));
  const boards = [0, 1, 0, 0, 1, 1, 1, 0, -1];
  const s = play({ ...base, cells, boards, must: 8 }, 8 * 9 + 2);
  assert.deepEqual(s.line, []);
  assert.deepEqual(rules.result(s), { win: [0] });
  const draw = play({ ...base, cells, boards: [0, 1, 0, 2, 1, 1, 1, 0, -1], must: 8 }, 8 * 9 + 2);
  assert.deepEqual(rules.result(draw), { win: [] });
});
