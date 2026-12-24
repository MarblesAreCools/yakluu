import { test } from "node:test";
import assert from "node:assert/strict";
import { allowed, color, kind, rules, WILD, WILD4, SKIP, TURN, TWO, type Last, type LastMove } from "../../src/lib/games/rules/last.ts";
import { playOut, setup } from "./helpers.ts";

/** The nth card with this color and kind (wild ones have color 4). */
const card = (c: number, k: number, nth = 0) => Array.from({ length: 108 }, (_, i) => i).filter((i) => color(i) === c && kind(i) === k)[nth];
/** A table to try something on: a red 5 lies there, seat 0 goes. */
const table = (hands: number[][], more: Partial<Last> = {}): Last => {
  const used = [...hands.flat(), card(0, 5)];
  return { ...rules.setup(setup(1, hands.length)), hands, pile: [card(0, 5)], color: 0, deck: Array.from({ length: 108 }, (_, i) => i).filter((i) => !used.includes(i)), ...more };
};
const sizes = (s: Last) => s.hands.map((h) => h.length);
const other = [card(2, 1), card(2, 2), card(2, 3)];

test("108 cards: the usual ones", () => {
  const all = Array.from({ length: 108 }, (_, i) => i);
  const count = (c: number, k: number) => all.filter((i) => color(i) === c && kind(i) === k).length;
  for (let c = 0; c < 4; c++) for (let k = 0; k <= TWO; k++) assert.equal(count(c, k), k ? 2 : 1);
  assert.equal(count(4, WILD), 4);
  assert.equal(count(4, WILD4), 4);
});

test("the start: seven each, and a number to begin with", () => {
  for (let i = 0; i < 50; i++) {
    const s = rules.setup(setup(i, 10));
    assert.deepEqual(sizes(s), Array(10).fill(7));
    assert.ok(kind(s.pile[0]) < 10);
    assert.equal(s.color, color(s.pile[0]));
    assert.equal(new Set([...s.hands.flat(), ...s.deck, ...s.pile]).size, 108);
  }
});

test("color or number must match, wild ones always do", () => {
  const s = table([[card(0, 9), card(1, 5), card(1, 9), card(4, WILD), card(4, WILD4)], other]);
  assert.deepEqual(s.hands[0].map((c) => allowed(s, c)), [true, true, false, true, true]);
  assert.equal(rules.act(s, 0, { play: card(1, 9) }), null);
  assert.equal(rules.act(s, 0, { play: card(0, 8) }), null, "not in the hand");
  assert.equal(rules.act(s, 1, { draw: true }), null, "not their turn");
  assert.equal(rules.act(s, 0, { play: card(4, WILD) }), null, "no color picked");
  assert.equal(rules.act(s, 0, { play: card(4, WILD), color: 4 }), null);
  const n = rules.act(s, 0, { play: card(4, WILD), color: 2 })!;
  assert.equal(n.color, 2);
  assert.equal(n.next, 1);
  assert.ok(rules.act(n, 1, { play: other[0] }));
});

test("skip, turn around, draw two and four", () => {
  const of = (c: number, players: number, more: Partial<Last> = {}) => {
    const s = table([[c, card(3, 1), card(3, 2)], ...Array.from({ length: players - 1 }, (_, i) => [card(2, i + 1), card(1, i + 1)])], more);
    const n = rules.act(s, 0, color(c) === 4 ? { play: c, color: 1 } : { play: c })!;
    return [n.next, n.dir, ...sizes(n)];
  };
  assert.deepEqual(of(card(0, SKIP), 3), [2, 1, 2, 2, 2]);
  assert.deepEqual(of(card(0, SKIP), 2), [0, 1, 2, 2]);
  assert.deepEqual(of(card(0, TURN), 3), [2, -1, 2, 2, 2]);
  assert.deepEqual(of(card(0, TURN), 3, { dir: -1 }), [1, 1, 2, 2, 2]);
  assert.deepEqual(of(card(0, TURN), 2).slice(0, 1), [0]);
  assert.deepEqual(of(card(0, TWO), 3), [2, 1, 2, 4, 2]);
  assert.deepEqual(of(card(0, TWO), 3, { dir: -1 }), [1, -1, 2, 2, 4]);
  assert.deepEqual(of(card(4, WILD4), 2), [0, 1, 2, 6]);
});

test("after drawing: play that one or pass", () => {
  const s = table([[card(0, 1), card(1, 2)], other], { deck: [card(3, 3), card(0, 7)] });
  assert.equal(rules.act(s, 0, { pass: true }), null, "draw first");
  const n = rules.act(s, 0, { draw: true })!;
  assert.equal(n.next, 0);
  assert.equal(n.drew, card(0, 7));
  assert.equal(rules.act(n, 0, { draw: true }), null);
  assert.equal(rules.act(n, 0, { play: card(0, 1) }), null, "only the one just drawn");
  assert.equal(rules.act(n, 0, { pass: true })!.next, 1);
  assert.equal(rules.act(n, 0, { play: card(0, 7) })!.next, 1);
  // One that doesn't fit ends the turn at once.
  const e = rules.act({ ...s, deck: [card(3, 3)] }, 0, { draw: true })!;
  assert.deepEqual([e.next, e.drew, e.hands[0].length], [1, -1, 3]);
});

test("the last card must be said", () => {
  const s = table([[card(0, 1), card(1, 2)], other]);
  assert.deepEqual(sizes(rules.act(s, 0, { play: card(0, 1), last: true })!), [1, 3]);
  const n = rules.act(s, 0, { play: card(0, 1) })!;
  assert.deepEqual(sizes(n), [3, 3]);
  assert.equal(n.log.at(-1)!.forgot, true);
});

test("first out wins", () => {
  const n = rules.act(table([[card(0, TWO)], other, other]), 0, { play: card(0, TWO) })!;
  assert.deepEqual(rules.result(n), { win: [0] });
  assert.deepEqual(rules.turn(n), []);
  assert.equal(rules.act(n, 2, { draw: true }), null);
});

test("the played pile is shuffled back in, all but its top", () => {
  const pile = [card(3, 1), card(3, 2), card(0, 5)];
  const n = rules.act(table([[card(1, 1), card(1, 2)], other], { deck: [], pile }), 0, { draw: true })!;
  assert.deepEqual(n.pile, [card(0, 5)]);
  assert.equal(n.deck.length, 1);
  // Nothing left at all: the turn just goes on.
  const e = rules.act(table([[card(1, 1), card(1, 2)], other], { deck: [] }), 0, { draw: true })!;
  assert.deepEqual([e.next, ...sizes(e)], [1, 2, 3]);
});

test("nonsense is refused", () => {
  const s = table([[card(0, 1), card(4, WILD)], other]);
  for (const m of [null, 5, "x", {}, { play: "1" }, { play: 1.5 }, { play: -1 }, { play: card(4, WILD), color: "1" }, { draw: 1 }, { play: card(0, 1), last: "yes" }, { play: card(0, 1), draw: true }])
    assert.equal(rules.act(s, 0, m as LastMove) ?? null, null, JSON.stringify(m));
});

test("whole games", () => {
  for (let i = 0; i < 40; i++)
    for (const n of [2, 3, 4, 7, 10]) {
      const s = playOut<Last, LastMove>(rules, setup(i, n), (s, seat, r) => {
        const ok = s.hands[seat].filter((c) => allowed(s, c));
        if (ok.length) return { play: ok[Math.floor(r() * ok.length)], color: Math.floor(r() * 4), last: r() < 0.7 };
        return s.drew === -1 ? { draw: true } : { pass: true };
      }, 5000);
      assert.equal(new Set([...s.hands.flat(), ...s.deck, ...s.pile]).size, 108, "a card got lost");
    }
});
