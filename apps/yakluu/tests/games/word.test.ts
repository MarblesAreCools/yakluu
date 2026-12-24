import { test } from "node:test";
import assert from "node:assert/strict";
import { deal } from "../../src/lib/games/deck.ts";
import { replay } from "../../src/lib/games/engine.ts";
import { at, marks, rules, score, TRIES, type Word } from "../../src/lib/games/rules/word.ts";
import { answers } from "../../src/lib/games/words/answers.ts";
import { playOut, setup } from "./helpers.ts";

const begin = async (seed: number, players: number, lang: string, words: number) => setup(seed, players, await deal("word", { lang, words }, [], seed));

test("plays to the end", async () => {
  for (const lang of ["en", "es"])
    for (const players of [2, 3, 10])
      for (const words of [1, 3, 5])
        for (let seed = 0; seed < 4; seed++) {
          const g = await begin(seed, players, lang, words);
          const list = answers(lang);
          const s = playOut<Word, string>(rules, g, (s, seat, r) => (r() < 0.25 ? s.words[at(s, seat)] : r() < 0.1 ? "xxxxx" : list[Math.floor(r() * list.length)]));
          assert.equal(s.words.length, words);
          assert.equal(new Set(s.words).size, words);
          const points = score(s);
          assert.deepEqual(rules.result(s)!.win, points.flatMap((p, i) => (p === Math.max(...points) ? [i] : [])));
        }
});

test("letters that come twice", () => {
  assert.deepEqual(marks("crane", "crane"), [2, 2, 2, 2, 2]);
  assert.deepEqual(marks("apple", "paper"), [1, 1, 2, 0, 1]);
  // One E in the word, and it's the one in place that counts.
  assert.deepEqual(marks("eerie", "crane"), [0, 0, 1, 0, 2]);
  assert.deepEqual(marks("sassy", "glass"), [1, 1, 0, 2, 0]);
  assert.deepEqual(marks("allay", "llama"), [1, 2, 1, 1, 0]);
  assert.deepEqual(marks("nñnnn", "ñandu"), [0, 1, 2, 0, 0]);
});

test("what counts as a try", async () => {
  const s = { ...rules.setup(await begin(1, 2, "en", 1)), words: ["crane"] };
  for (const no of ["", "cran", "cranes", "CRANE", "zzzzz", "niños", 5, null, ["crane"], { length: 5 }]) assert.equal(rules.act(s, 0, no as string), null, String(no));
  const one = rules.act(s, 0, "slate")!;
  assert.deepEqual(one.tries[0], [["slate"]]);
  const found = rules.act(one, 0, "crane")!;
  assert.deepEqual(rules.turn(found), [1]);
  assert.equal(rules.act(found, 0, "slate"), null);
  assert.equal(rules.result(found), null);
});

test("points, and nothing given away before all are done", async () => {
  let s: Word = { ...rules.setup(await begin(1, 2, "en", 3)), words: ["crane", "slate", "tiger"] };
  const go = (seat: number, ...words: string[]) => words.forEach((w) => (s = rules.act(s, seat, w)!));
  go(0, "crane", "tiger", "slate");
  assert.deepEqual(score(s), [0, 0]);
  go(1, ...Array(TRIES).fill("house"));
  assert.deepEqual(score(s), [6, 0]);
  go(1, "slate");
  assert.deepEqual(score(s), [11, 6]);
  go(0, ...Array(TRIES).fill("house"));
  go(1, "house", "tiger");
  assert.deepEqual(score(s), [11, 11]);
  assert.deepEqual(rules.result(s), { win: [0, 1] });
});

test("a start this app has no words for just waits", () => {
  const g = setup(1, 2, { lang: "en", words: 1, key: 1, at: 0, lens: "99999" });
  for (let seed = 0; seed < 20; seed++) assert.doesNotThrow(() => replay(rules, { ...g, seed }, [{ seat: 0, n: 1, data: '"crane"' }]));
  assert.equal(replay(rules, setup(1, 2), [{ seat: 0, n: 1, data: '"crane"' }]).used, 0);
});
