import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { find, GAMES, options } from "../../src/lib/games/list.ts";
import { run, suggestions } from "../../src/lib/games/commands.ts";
import { deal, draw, loadDeck, loadDecks } from "../../src/lib/games/deck.ts";

test("every game has its own names", () => {
  assert.ok(GAMES.length >= 20);
  const names = GAMES.flatMap((g) => [g.id, ...g.also]);
  assert.deepEqual(names.filter((n, i) => names.indexOf(n) !== i), []);
  for (const n of names) assert.match(n, /^[a-z0-9]+$/);
});

test("the names people know find them", () => {
  for (const [q, id] of [["uno", "last"], ["tetris", "blocks"], ["wordle", "word"], ["connect", "four"], ["tru", "truth"], ["Would you", "rather"], ["snakes", "snake"]])
    assert.equal(find(q)[0]?.id, id, q);
});

test("commands", () => {
  const luck = () => 0.5;
  assert.equal(run("hello"), null);
  assert.equal(run("/what is this"), null);
  assert.equal(run("/usr/bin"), null);
  assert.deepEqual(run("/flip", luck), { say: "🪙 Tails!" });
  assert.deepEqual(run("/roll", luck), { say: "🎲 d6: 4" });
  assert.deepEqual(run("/roll 2d10", luck), { say: "🎲 2d10: 6 + 6 = 12" });
  assert.ok("error" in run("/roll 99d9")!);
  assert.deepEqual(run("/choose a, b, c", luck), { say: "🤔 a, b, c? I say: b" });
  assert.ok("error" in run("/choose a")!);
  assert.equal((run("/uno") as any).game.id, "last");
  assert.deepEqual((run("/truth couples 20") as any).opt, { mode: "couples", rounds: 20 });
  assert.deepEqual((run("/rather 18+") as any).opt, { mode: "adults" });
  assert.ok("error" in run("/truth pirates")!);
  assert.deepEqual(suggestions("/che").map((c) => c.name), ["chess", "checkers"]);
  assert.deepEqual(suggestions("/chess now"), []);
  assert.deepEqual(suggestions("hi /che"), []);
});

test("no question comes twice in a chat until all have been asked", async () => {
  const opt = { mode: "friends", rounds: 10 };
  const len = (await loadDeck("friends/truth")).length;
  assert.ok(len >= 250);
  const games: { id: string; start: string; moves: number }[] = [];
  const seen: number[] = [];
  while (seen.length + 10 <= len) {
    const o = await deal("truth", opt, games, 100 + games.length);
    for (let i = 0; i < 10; i++) seen.push(draw(o, i));
    // Others in between don't matter.
    games.unshift({ id: "x", start: JSON.stringify({ g: "truth", seed: 1, players: ["a", "b"], opt: { ...o, mode: "family" } }), moves: 4 });
    games.unshift({ id: "x", start: JSON.stringify({ g: "truth", seed: 1, players: ["a", "b"], opt: o }), moves: 18 });
  }
  assert.equal(new Set(seen).size, seen.length);
  assert.ok(seen.every((i) => i >= 0 && i < len));
});

test("one that was hardly played gives its questions back", async () => {
  const opt = { mode: "friends", rounds: 40 };
  const o = await deal("rather", opt, [], 1);
  const start = JSON.stringify({ g: "rather", seed: 1, players: ["a", "b"], opt: o });
  assert.equal((await deal("rather", opt, [{ id: "x", start, moves: 0 }], 2)).at, 0);
  assert.equal((await deal("rather", opt, [{ id: "x", start, moves: 5 }], 2)).at, 6);
});

test("an app with fewer questions says so", async () => {
  const start = { g: "rather", seed: 1, players: ["a", "b"], opt: { mode: "friends", key: 1, at: 0, lens: "9999" } };
  assert.equal(await loadDecks(start), null);
  assert.equal((await loadDecks({ ...start, opt: { ...start.opt, lens: "100" } }))?.length, 1);
});

test("every game is there", () => {
  for (const g of GAMES) {
    const files = [g.rules, g.board].map((f) => /import\("\.\/(.+?)"\)/.exec(String(f))?.[1]);
    for (const f of files) assert.ok(existsSync(new URL(`../../src/lib/games/${f}`, import.meta.url)), `${g.id}: ${f}`);
    assert.deepEqual(Object.keys(options(g)), (g.options ?? []).map((o) => o.key));
  }
});

test("the next game starts after every question anyone may have seen", async () => {
  const chat = async (g: string, opt: Options, players: number, moves: number) => {
    const first: Start = { g, seed: 1, players: Array.from({ length: players }, (_, i) => String(i).repeat(64)), opt: await deal(g, opt, [], 1) };
    const next = await deal(g, opt, [{ id: "a", start: JSON.stringify(first), moves }], 2);
    assert.equal(next.key, first.opt.key);
    return Number(next.at) - Number(first.opt.at);
  };
  const trivia = { topic: "mix", rounds: 10 };
  assert.equal(await chat("trivia", trivia, 2, 0), 0, "nobody opened it");
  // One player may have made all the moves, and is looking at one more.
  assert.equal(await chat("trivia", trivia, 2, 4), 5);
  assert.equal(await chat("trivia", trivia, 2, 20), 10, "never more than it had");
  // Three words to choose from for each drawing.
  assert.equal(await chat("draw", { level: "easy", turns: 2 }, 3, 2), 9);
  assert.equal(await chat("draw", { level: "easy", turns: 2 }, 3, 90), 18);
  assert.equal(await chat("word", { lang: "en", words: 3 }, 2, 30), 3);
});
