import { test } from "node:test";
import assert from "node:assert/strict";
import { clean, fold, FORFEIT, isWord, LETTERS, MISSES, rules, type Hangman, type HangmanMove } from "../../src/lib/games/rules/hangman.ts";
import { playOut, setup } from "./helpers.ts";

const begin = (word: string, hint?: string) => rules.act(rules.setup(setup(1, 2, { rounds: 2 })), 0, hint === undefined ? { set: word } : { set: word, hint });
const guess = (s: Hangman, ...letters: string[]) => letters.reduce((x, letter) => rules.act(x, 1, { letter })!, s);

test("which words are fine", () => {
  for (const w of ["casa", "Ñandú", "pingüino", "rock'n roll", "well-known", "ab", "a b", "a".repeat(30)]) assert.ok(isWord(w), w);
  for (const w of ["", "a", "a-", "--", "a1", "a".repeat(31), "hola!", "naïve", "über ß", "привет", "a\nb", "a  b", " ab"]) assert.ok(!isWord(w), w);
  assert.equal(clean("  it’s \n me "), "it's me");
  assert.equal(clean("n\u0303u"), "ñu");
  assert.equal(begin("  dos   gatos ")!.word, "dos gatos");
  assert.equal(begin("x1"), null);
  assert.equal(begin("casa", "x".repeat(61)), null);
  assert.equal(begin("casa", "  where you live ")!.hint, "where you live");
});

test("accents fold, ñ is a letter of its own", () => {
  assert.equal(fold("Árbol ÑÜ"), "arbol ñu");
  assert.equal(LETTERS.length, 27);
  const s = guess(begin("Año")!, "n");
  assert.equal(s.misses, 1);
  assert.equal(guess(s, "a", "o").ends.length, 0);
  assert.deepEqual(guess(s, "a", "o", "ñ").points, [0, MISSES - 1]);
  assert.deepEqual(guess(begin("sí")!, "s", "i").points, [0, MISSES]);
});

test("letters count once, and only for the one who guesses", () => {
  const s = begin("casa")!;
  assert.deepEqual(rules.turn(s), [1]);
  assert.equal(rules.act(s, 0, { letter: "c" }), null);
  assert.equal(rules.act(guess(s, "x"), 1, { letter: "x" }), null);
  for (const letter of ["C", "é", "", "ab", "1", " "]) assert.equal(rules.act(s, 1, { letter }), null, letter);
});

test("the whole thing at once", () => {
  const s = begin("Doña Rosa-Luz")!;
  assert.deepEqual(rules.act(s, 1, { word: "doña rosa luz" })!.points, [0, MISSES]);
  const wrong = rules.act(s, 1, { word: "dona rosa luz" })!;
  assert.equal(wrong.misses, 1);
  assert.equal(rules.act(wrong, 1, { word: "Dona Rosa Luz" }), null, "the same wrong one again costs nothing");
});

test("all misses used: the setter gets points, and it's the other's turn to set one", () => {
  let s = guess(begin("casa")!, ..."bdefghi".slice(0, MISSES - 1));
  assert.equal(s.ends.length, 0);
  s = guess(s, "z");
  assert.deepEqual(s.points, [FORFEIT, 0]);
  assert.deepEqual(s.ends.map((e) => [e.word, e.solved]), [["casa", false]]);
  assert.deepEqual(rules.turn(s), [1]);
  assert.equal(s.word, "");
  s = rules.act(s, 1, { set: "ola" })!;
  assert.deepEqual(rules.turn(s), [0]);
  s = rules.act(s, 0, { word: "ola" })!;
  assert.deepEqual(rules.result(s), { win: [1 - 1] });
});

test("nonsense is refused", () => {
  const fresh = rules.setup(setup(1));
  for (const m of [null, 1, {}, { set: 5 }, { set: "casa", hint: 5 }, { set: "a".repeat(5000) }, { letter: "a" }, { word: "casa" }])
    assert.equal(rules.act(fresh, 0, m as HangmanMove) ?? null, null, JSON.stringify(m));
  for (const m of [null, 1, {}, { set: "casa" }, { letter: 5 }, { letter: ["a"] }, { word: 5 }, { word: "" }, { word: "x".repeat(99) }, { letter: "a", word: "casa" }])
    assert.equal(rules.act(begin("casa")!, 1, m as HangmanMove) ?? null, null, JSON.stringify(m));
  assert.equal(rules.setup(setup(1, 2, { rounds: 1e9 })).rounds, 2);
});

test("whole games", () => {
  const words = ["casa", "Ñandú", "two words", "it's-me"];
  for (let i = 0; i < 40; i++)
    for (const rounds of [2, 4, 6]) {
      const s = playOut<Hangman, HangmanMove>(rules, setup(i, 2, { rounds }), (s, _p, r) => {
        const any = words[Math.floor(r() * words.length)];
        if (!s.word) return { set: any };
        return r() < 0.1 ? { word: any } : { letter: LETTERS[Math.floor(r() * 27)] };
      });
      assert.equal(s.ends.length, rounds);
    }
});
