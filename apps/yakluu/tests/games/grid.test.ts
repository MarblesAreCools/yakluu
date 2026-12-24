import { test } from "node:test";
import assert from "node:assert/strict";
import { gridOf, MOST, pathOf, points, rules, score, shared, SIDE, type Grid } from "../../src/lib/games/rules/grid.ts";
import { loadWords } from "../../src/lib/games/words/hunt.ts";
import { playOut, setup } from "./helpers.ts";

/** Words along random paths, allowed or not. */
const wander = (s: Grid, r: () => number) =>
  Array.from({ length: Math.floor(r() * 6) }, () => {
    let at = Math.floor(r() * 16);
    let word = s.letters[at];
    for (let n = 2 + Math.floor(r() * 4); n > 0; n--) {
      at = Math.max(0, Math.min(15, at + [1, -1, SIDE, -SIDE, SIDE + 1][Math.floor(r() * 5)]));
      word += s.letters[at];
    }
    return word;
  });

test("plays to the end", () => {
  for (const lang of ["en", "es"])
    for (const players of [2, 5, 10])
      for (let seed = 0; seed < 15; seed++) playOut<Grid, string[]>(rules, setup(seed, players, { lang, minutes: 1 }), (s, _seat, r) => wander(s, r));
});

const cats = { letters: [..."catsxoerxxxxxxxx"], lists: [null, null] } as Grid;

test("paths", () => {
  assert.deepEqual(pathOf(cats.letters, "cat"), [0, 1, 2]);
  assert.deepEqual(pathOf(cats.letters, "cats"), [0, 1, 2, 3]);
  assert.deepEqual(pathOf(cats.letters, "coat"), [0, 5, 1, 2]);
  // Not next to each other; twice the same one.
  assert.equal(pathOf(cats.letters, "cts"), null);
  assert.equal(pathOf(cats.letters, "tat"), null);
  assert.equal(pathOf(cats.letters, ""), null);
  // The first way it tries is a dead end.
  assert.deepEqual(pathOf([..."abacxxxxxxxxxxxx"], "bac"), [1, 2, 3]);
});

test("only words that are there, once each", () => {
  for (const no of [["ca"], ["cat", "cat"], ["dog"], ["CAT"], "cat", [5], [null], { 0: "cat" }, Array(MOST + 1).fill("cat"), ["catsxoerx"]])
    assert.equal(rules.act(cats, 0, no as string[]), null, JSON.stringify(no).slice(0, 40));
  const one = rules.act(cats, 0, ["cat", "coat", "toe"])!;
  assert.equal(rules.act(one, 0, ["cats"]), null);
  assert.deepEqual(rules.turn(one), [1]);
  assert.deepEqual(score(one), ["", ""]);
  const both = rules.act(one, 1, ["cat", "cats"])!;
  assert.deepEqual([...shared(both)], ["cat"]);
  // Toe and coat against cats.
  assert.deepEqual(score(both), [2, 1]);
  assert.deepEqual(rules.result(both), { win: [0] });
  assert.deepEqual(rules.result(rules.act(rules.act(cats, 0, [])!, 1, [])!), { win: [0, 1] });
});

test("longer words are worth more", () => {
  assert.deepEqual([3, 4, 5, 6, 7, 8].map((n) => points("a".repeat(n))), [1, 1, 2, 3, 5, 11]);
});

test("a list as long as it may be is quick to check", () => {
  const same = { letters: Array(16).fill("a"), lists: [null] } as Grid;
  const t = performance.now();
  rules.act(same, 0, Array.from({ length: MOST }, (_, i) => "a".repeat(7) + "bcdefgh"[i % 7]));
  assert.ok(performance.now() - t < 500);
});

test("there's plenty to find, whatever the letters", async () => {
  for (const lang of ["en", "es"]) {
    const { good, has } = await loadWords(lang as "en");
    let least = Infinity;
    for (let seed = 0; seed < 400; seed++) {
      const letters = gridOf(seed * 7919, lang);
      assert.equal(letters.length, 16);
      const n = good.filter((w) => pathOf(letters, w)).length;
      least = Math.min(least, n);
    }
    assert.ok(least >= 6, `${lang}: ${least}`);
    assert.ok(has(lang === "es" ? "casa" : "house"));
  }
});
