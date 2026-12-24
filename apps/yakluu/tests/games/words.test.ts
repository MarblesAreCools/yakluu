import { test } from "node:test";
import assert from "node:assert/strict";
import { answers, known } from "../../src/lib/games/words/answers.ts";
import { loadWords } from "../../src/lib/games/words/hunt.ts";

test("words to look for", () => {
  for (const lang of ["en", "es"]) {
    const list = answers(lang);
    assert.ok(list.length >= 1200, `${lang}: ${list.length}`);
    assert.equal(new Set(list).size, list.length);
    for (const w of list) {
      assert.match(w, lang === "es" ? /^[a-zñ]{5}$/ : /^[a-z]{5}$/);
      assert.ok(known(lang, w), w);
    }
  }
  assert.ok(answers("es").includes("señal"));
});

test("words that count as a try", () => {
  for (const [lang, w] of [["en", "crane"], ["en", "aahed"], ["es", "niños"], ["es", "arbol"]]) assert.ok(known(lang, w), w);
  for (const [lang, w] of [["en", "zzzzz"], ["en", "aaaaa"], ["en", "tree"], ["en", ""], ["en", "trees "], ["es", "crane"], ["es", "ñññññ"]]) assert.ok(!known(lang, w), w);
});

test("words of the hunt", async () => {
  const en = await loadWords("en");
  const es = await loadWords("es");
  for (const w of ["cat", "cats", "tree", "mountain", "zebra", "quiz"]) assert.ok(en.has(w), w);
  for (const w of ["", "c", "ca", "catz", "mountainss", "mountai", "ñu", "xqz"]) assert.ok(!en.has(w), w);
  for (const w of ["sol", "niño", "montaña", "cancion", "perro"]) assert.ok(es.has(w), w);
  for (const w of ["", "montañ", "tree", "zzz"]) assert.ok(!es.has(w), w);
  for (const l of [en, es]) {
    assert.ok(l.good.length > 4000);
    for (const w of l.good) assert.ok(l.has(w) && w.length >= 4 && w.length <= 8, w);
  }
});
