import { test } from "node:test";
import assert from "node:assert/strict";
import { deal } from "../../src/lib/games/deck.ts";
import { topic } from "../../src/lib/games/questions/trivia.ts";
import { answered, order, rules, score, TIME, type Answer, type Trivia } from "../../src/lib/games/rules/trivia.ts";
import { playOut, setup } from "./helpers.ts";

test("the questions", () => {
  const all = topic("mix");
  const parts = ["world", "science", "fun", "games", "life"].map(topic);
  for (const p of parts) assert.ok(p.length >= 90, String(p.length));
  assert.deepEqual(parts.flat(), all);
  assert.equal(new Set(all.map((q) => q[0])).size, all.length);
  for (const q of all) {
    assert.equal(q.length, 5);
    assert.ok(q[0].length <= 120 && q.slice(1).every((x) => x.length <= 40 && x.trim()), q[0]);
    assert.equal(new Set(q.slice(1).map((x) => x.toLowerCase())).size, 4, q[0]);
    assert.doesNotMatch(q.join(" "), /current|nowadays|so far|today/i);
  }
  assert.deepEqual(topic("nothing"), []);
});

test("plays to the end", async () => {
  for (const players of [2, 3, 10])
    for (const rounds of [10, 20])
      for (let seed = 0; seed < 8; seed++) {
        const g = setup(seed, players, await deal("trivia", { topic: "mix", rounds }, [], seed));
        const s = playOut<Trivia, Answer>(rules, g, (_s, _seat, r) => ({ a: Math.floor(r() * 6) - 1, t: Math.floor(r() * 210) }));
        assert.ok(s.answers.every((a) => a.length === rounds));
      }
});

test("the right one is anywhere, and the same place for everyone", () => {
  const places = [0, 0, 0, 0];
  for (let seed = 0; seed < 400; seed++) places[order(seed, seed % 20).indexOf(0)]++;
  assert.ok(places.every((n) => n > 60), places.join());
  assert.deepEqual(order(5, 3), order(5, 3));
});

test("points for being right, more for being fast, and nothing given away", () => {
  let s = rules.setup(setup(9, 2, { rounds: 10 }));
  const right = (i: number) => order(9, i).indexOf(0);
  const go = (seat: number, a: number, t: number) => (s = rules.act(s, seat, { a, t })!);
  go(0, right(0), 0);
  go(0, right(1), 100);
  assert.deepEqual(score(s), [0, 0]);
  go(1, (right(0) + 1) % 4, 5);
  assert.deepEqual(score(s), [150, 0]);
  go(1, right(1), TIME);
  assert.deepEqual(score(s), [275, 100]);
  go(1, -1, TIME);
  assert.equal(answered(s, 1, 2)!.right, false);
  assert.equal(answered(s, 0, 2), null);
  for (const no of [null, 1, {}, { a: 4, t: 0 }, { a: -2, t: 0 }, { a: 1 }, { a: 1, t: -1 }, { a: 1, t: TIME + 1 }, { a: 1, t: 1.5 }, { a: "1", t: 1 }])
    assert.equal(rules.act(s, 0, no as Answer), null, JSON.stringify(no));
});
