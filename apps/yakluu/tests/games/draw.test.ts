import { test } from "node:test";
import assert from "node:assert/strict";
import { deal } from "../../src/lib/games/deck.ts";
import { words } from "../../src/lib/games/questions/draw.ts";
import { current, drawer, isClose, isRight, PART, PARTS, rules, score, TRIES, type Draw, type DrawMove } from "../../src/lib/games/rules/draw.ts";
import { HIGH, lineOf, pack, simplify, unpack, WIDE, type Stroke } from "../../src/lib/games/words/ink.ts";
import { rng } from "../../src/lib/games/engine.ts";
import { playOut, setup } from "./helpers.ts";

const begin = async (seed: number, players: number, turns: number, level = "easy") => setup(seed, players, await deal("draw", { level, turns }, [], seed));

test("the words", () => {
  assert.ok(words.easy.length >= 250 && words.hard.length >= 200);
  for (const list of [words.easy, words.hard])
    list.forEach((w, i) => {
      assert.match(w, /^[A-Za-z][A-Za-z -]{1,28}$/);
      // Two that count as the same guess would be unfair.
      assert.deepEqual(list.filter((x, k) => k !== i && isRight(x, w)), [], w);
    });
});

test("plays to the end", async () => {
  for (const players of [2, 3, 10])
    for (const turns of [1, 2, 3])
      for (let seed = 0; seed < 5; seed++) {
        const s = playOut<Draw, DrawMove>(rules, await begin(seed, players, turns, seed % 2 ? "easy" : "hard"), (s, _seat, r) => {
          const d = s.drawings[current(s)];
          const x = r();
          if (x < 0.05) return { w: 7 };
          if (!d) return { w: Math.floor(r() * 3) };
          if (!d.sent) return x < 0.5 ? { d: "AAAAA" } : { d: "AAAAAgg", end: 1 };
          return { g: r() < 0.3 ? `${d.word.toUpperCase()}s` : `no ${Math.floor(r() * 50)} ${"abcdefghij"[Math.floor(r() * 10)]}` };
        });
        assert.equal(s.drawings.length, players * turns);
        for (let i = 0; i < players; i++) assert.equal(s.drawings.filter((_, k) => drawer(s, k) === i).length, turns);
      }
});

test("one after the other", async () => {
  let s = rules.setup(await begin(4, 3, 1));
  assert.equal(new Set(s.offers.flat()).size, 9);
  const go = (seat: number, m: unknown) => {
    const next = rules.act(s, seat, m as DrawMove);
    if (next) s = next;
    return next !== null;
  };
  assert.deepEqual(rules.turn(s), [0]);
  for (const no of [{ w: 3 }, { w: "0" }, { d: "AAAAA", end: 1 }, { g: "cat" }, null, "x"]) assert.ok(!go(0, no), JSON.stringify(no));
  assert.ok(!go(1, { w: 0 }));
  assert.ok(go(0, { w: 1 }));
  assert.equal(s.drawings[0].word, s.offers[0][1]);
  assert.ok(!go(1, { g: "cat" }));
  for (const no of [{ d: "<b>" }, { d: "A".repeat(PART + 1) }, { d: 5 }, { w: 0 }]) assert.ok(!go(0, no), JSON.stringify(no).slice(0, 30));
  assert.ok(go(0, { d: "A".repeat(PART) }));
  assert.ok(go(0, { d: "AAAAA", end: 1 }));
  assert.ok(!go(0, { d: "AAAAA" }));
  assert.deepEqual(rules.turn(s), [1, 2]);
  const { word } = s.drawings[0];
  assert.ok(!go(0, { g: word }));
  for (const no of [{ g: "" }, { g: " -! " }, { g: "a".repeat(41) }, { g: 5 }]) assert.ok(!go(1, no), JSON.stringify(no));
  assert.ok(go(1, { g: "qqqq" }));
  // Not twice the same.
  assert.ok(!go(1, { g: " QQqq " }));
  assert.ok(go(1, { g: ` ${word.toUpperCase()} ` }));
  assert.deepEqual(score(s), [2, 5, 0]);
  assert.deepEqual(rules.turn(s), [2]);
  assert.ok(!go(1, { g: "more" }));
  for (let i = 0; i < TRIES; i++) assert.ok(go(2, { g: "q".repeat(i + 2) }));
  assert.deepEqual(score(s), [2, 5, 0]);
  assert.deepEqual(rules.turn(s), [1]);
  assert.equal(current(s), 1);
});

test("a drawing has an end", async () => {
  let s = rules.act(rules.setup(await begin(4, 2, 1)), 0, { w: 0 })!;
  for (let i = 1; i < PARTS; i++) s = rules.act(s, 0, { d: "A" })!;
  assert.equal(rules.act(s, 0, { d: "A" }), null);
  assert.ok(rules.act(s, 0, { d: "A", end: 1 }));
  assert.ok(JSON.stringify({ d: "A".repeat(PART), end: 1 }).length <= 4000);
});

test("guesses that count", () => {
  for (const [g, w] of [["Cat", "cat"], ["cats", "cat"], ["icecream", "ice cream"], ["Ice-Cream", "ice cream"], ["glass", "glasses"], ["pant", "pants"], ["café", "cafe"], ["a kite", "kite"], ["x ray", "X-ray"], ["donut!", "donut"]])
    assert.ok(isRight(g, w), `${g} / ${w}`);
  for (const [g, w] of [["car", "cat"], ["ca", "cat"], ["", "cat"], ["sun", "son"], ["s", "s cat"]]) assert.ok(!isRight(g, w), `${g} / ${w}`);
  for (const [g, w] of [["car", "cat"], ["cart", "cat"], ["guitr", "guitar"], ["gitars", "guitar"], ["umbrela", "umbrella"]]) assert.ok(isClose(g, w), `${g} / ${w}`);
  for (const [g, w] of [["dog", "cat"], ["gutr", "guitar"], ["cat", "cats"], ["", "a"]]) assert.ok(!isClose(g, w), `${g} / ${w}`);
});

test("strokes survive being packed", () => {
  const r = rng(3);
  const strokes: Stroke[] = Array.from({ length: 60 }, () => ({ color: Math.floor(r() * 9), size: Math.floor(r() * 3), points: Array.from({ length: 2 * (1 + Math.floor(r() * 30)) }, (_, i) => Math.round(r() * (i % 2 ? HIGH : WIDE))) }));
  const back = unpack(pack(strokes));
  assert.equal(back.length, strokes.length);
  back.forEach((b, i) => {
    const a = strokes[i];
    assert.deepEqual([b.color, b.size, b.points.slice(0, 2), b.points.slice(-2)], [a.color, a.size, a.points.slice(0, 2), a.points.slice(-2)]);
  });
  // Again gives the same: the parts of a drawing can be sent one by one.
  assert.equal(pack(back), pack(strokes));
  for (const junk of ["", ".", "A", "AAAA", "__AAA", "AAAAA.!!!!!", "AAAAAA", "é"]) assert.ok(unpack(junk).length <= 1);
});

test("a straight line needs two points, a circle some more", () => {
  assert.deepEqual(simplify(Array.from({ length: 200 }, (_, i) => Math.floor(i / 2))), [0, 0, 99, 99]);
  const circle = Array.from({ length: 400 }, (_, i) => Math.round(200 + 100 * (i % 2 ? Math.sin(i / 63.7) : Math.cos((i + 1) / 63.7))));
  const n = simplify(circle).length / 2;
  assert.ok(n > 10 && n < 60, String(n));
  assert.deepEqual(simplify([5, 5]), [5, 5]);
  assert.equal(lineOf([5, 6]), "M5 6L5 6");
});
