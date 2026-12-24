import { test } from "node:test";
import assert from "node:assert/strict";
import { rules, score } from "../../src/lib/games/rules/pairs.ts";
import { playOut, setup } from "./helpers.ts";

test("whole games", () => {
  for (const cards of [16, 24, 36])
    for (let players = 2; players <= 6; players++)
      for (let seed = 0; seed < 8; seed++) {
        const s = playOut(rules, setup(seed, players, { cards }), (_, __, r) => Math.floor(r() * cards), 6000);
        const n = score(s) as number[];
        assert.equal(n.reduce((a, b) => a + b), cards / 2);
        assert.deepEqual(rules.result(s)!.win, n.flatMap((x, i) => (x === Math.max(...n) ? [i] : [])));
      }
});

test("every symbol is there twice, and another seed mixes them another way", () => {
  const a = rules.setup(setup(1, 2, { cards: 36 })).cards;
  assert.equal(new Set(a).size, 18);
  for (const x of a) assert.equal(a.filter((y) => y === x).length, 2);
  assert.notDeepEqual(a, rules.setup(setup(2, 2, { cards: 36 })).cards);
  assert.equal(rules.setup(setup(2, 2, { cards: 1000 })).cards.length, 24);
});

test("a pair goes again; two others stay until the next one is turned", () => {
  let s = rules.setup(setup(1, 3, { cards: 16 }));
  const twin = (i: number) => s.cards.findIndex((c, k) => c === s.cards[i] && k !== i);
  const [a, b] = [0, twin(0)];
  s = rules.act(s, 0, a)!;
  assert.deepEqual(s.open, [a]);
  assert.equal(rules.act(s, 0, a), null, "the same one");
  assert.equal(rules.act(s, 1, b), null);
  s = rules.act(s, 0, b)!;
  assert.deepEqual(rules.turn(s), [0]);
  assert.deepEqual(score(s), [1, 0, 0]);
  assert.equal(rules.act(s, 0, a), null, "it's gone");
  const c = s.taken.indexOf(-1);
  const d = s.taken.findIndex((t, i) => t === -1 && i !== c && i !== twin(c));
  s = rules.act(rules.act(s, 0, c)!, 0, d)!;
  assert.deepEqual(rules.turn(s), [1]);
  assert.deepEqual(s.open, [c, d]);
  s = rules.act(s, 1, d)!;
  assert.deepEqual(s.open, [d]);
});
