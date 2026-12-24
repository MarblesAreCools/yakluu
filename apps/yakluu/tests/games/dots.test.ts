import { test } from "node:test";
import assert from "node:assert/strict";
import { around, rules, score, type Dots } from "../../src/lib/games/rules/dots.ts";
import { playOut, setup } from "./helpers.ts";

test("whole games", () => {
  for (const size of [3, 5, 7])
    for (const players of [2, 3, 4])
      for (let seed = 0; seed < 12; seed++) {
        const s = playOut(rules, setup(seed, players, { size }), (s, _, r) => Math.floor(r() * s.lines.length));
        const n = score(s) as number[];
        assert.equal(n.reduce((a, b) => a + b), size * size);
        const { win } = rules.result(s)!;
        n.forEach((x, i) => assert.equal(win.includes(i), x === Math.max(...n)));
      }
});

test("closing a box gives another turn, and two at once count", () => {
  let s: Dots = rules.setup(setup(1, 3, { size: 3 }));
  assert.equal(s.lines.length, 24);
  const [a, b] = [around(3, 0), around(3, 1)];
  const shared = a.find((l) => b.includes(l))!;
  const rest = [...new Set([...a, ...b])].filter((l) => l !== shared);
  assert.equal(rest.length, 6);
  for (const l of rest) s = rules.act(s, s.next, l)!;
  assert.equal(s.next, 0);
  assert.equal(rules.act(s, 0, rest[0]), null);
  assert.equal(rules.act(s, 1, shared), null);
  s = rules.act(s, 0, shared)!;
  assert.deepEqual(s.boxes.slice(0, 3), [0, 0, -1]);
  assert.equal(s.next, 0);
  assert.deepEqual(score(s), [2, 0, 0]);
});

test("a strange size is the usual one", () => {
  for (const size of [99, "x", -1]) assert.equal(rules.setup(setup(1, 2, { size })).size, 5);
});
