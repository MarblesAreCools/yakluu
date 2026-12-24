import { test } from "node:test";
import assert from "node:assert/strict";
import { replay } from "../../src/lib/games/engine.ts";
import * as truth from "../../src/lib/games/rules/truth.ts";
import * as choose from "../../src/lib/games/rules/choose.ts";
import * as know from "../../src/lib/games/rules/know.ts";
import * as lie from "../../src/lib/games/rules/lie.ts";
import * as rounds from "../../src/lib/games/rules/rounds.ts";
import { playOut, setup } from "./helpers.ts";

const one = <T>(l: T[], r: () => number) => l[Math.floor(r() * l.length)];
const each = (f: (seed: number, players: number) => void) => {
  for (let seed = 0; seed < 8; seed++) for (const n of [2, 3, 5]) f(seed, n);
};

test("truth or dare goes around", () => {
  each((seed, n) => {
    const s = playOut(truth.rules, setup(seed, n, { rounds: 10 }), (_s, _p, r) =>
      one<truth.TruthMove>([{ pick: "truth" }, { pick: "dare" }, { done: "yes" }, { skip: true }, { done: "x".repeat(2000) }], r));
    assert.equal(s.log.length, 10);
    assert.deepEqual(s.log.map((x) => x.seat), Array.from({ length: 10 }, (_, i) => i % n));
    // Each kind counts its own questions, so none is asked twice.
    for (const kind of ["truth", "dare"]) assert.deepEqual(s.log.filter((x) => x.kind === kind).map((x) => x.q), s.log.filter((x) => x.kind === kind).map((_, i) => i));
  });
});

test("everyone chooses at their own pace", () => {
  each((seed, n) => playOut(choose.rules, setup(seed, n, { rounds: 10 }), (_s, _p, r) => Math.floor(r() * 7) - 1));
  const s = { rounds: 2, options: 2, a: [[0, 1], [0, 0]] };
  assert.equal(choose.rules.result(s)?.text, "You chose the same 1 out of 2 times");
});

test("guessing what someone said", () => {
  each((seed, n) => {
    playOut(know.rules, setup(seed, n, { rounds: 6 }), (s, _p, r) =>
      one<know.KnowMove>([{ say: "tacos" }, { say: "  " }, { right: s.now.map(() => r() < 0.5) }], r));
  });
  // Seat 0 is the one asked first; seat 1 guessed right.
  const g = setup(1, 2, { rounds: 6 });
  const p = replay(know.rules, g, [
    { seat: 1, n: 1, data: '{"say":"Tacos"}' }, { seat: 0, n: 1, data: '{"say":"tacos"}' }, { seat: 0, n: 2, data: '{"right":[false,true]}' }]);
  assert.deepEqual(know.score(p.state), [0, 1]);
  assert.equal(p.state.done.length, 1);
});

test("two truths and a lie", () => {
  each((seed, n) => {
    playOut(lie.rules, setup(seed, n), (_s, _p, r) =>
      r() < 0.4 ? { say: ["a", "b", "c"] as [string, string, string], lie: Math.floor(r() * 3) } : { of: Math.floor(r() * n), lie: Math.floor(r() * 3) });
  });
  const g = setup(1);
  const says = (seat: number, l: number) => ({ seat, n: 1, data: JSON.stringify({ say: ["a", "b", "c"], lie: l }) });
  const p = replay(lie.rules, g, [{ seat: 1, n: 2, data: '{"of":0,"lie":2}' }, says(1, 0), says(0, 2), { seat: 0, n: 2, data: '{"of":1,"lie":1}' }]);
  assert.deepEqual(p.result?.win, [1]);
  assert.deepEqual(lie.score(p.state), [0, 2]);
});

test("rounds are written down by the first player", () => {
  for (const to of [1, 3, 5]) playOut(rounds.rules, setup(to, 3, { to }), (_s, _p, r) => Math.floor(r() * 5) - 1);
  assert.equal(rounds.rules.act(rounds.rules.setup(setup(1, 2, { to: 3 })), 1, 0), null);
});
