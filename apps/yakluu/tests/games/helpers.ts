// Plays games by themselves, in Node: npm run test:games.
import assert from "node:assert/strict";
import { replay, rng, type Move, type Rules, type Setup } from "../../src/lib/games/engine.ts";

/** Tries what `guess` comes up with until everyone's done. Then the same moves, in the
    orders they might arrive on other computers, must give the same game. */
export function playOut<S, M>(rules: Rules<S, M>, setup: Setup, guess: (s: S, seat: number, r: () => number) => M, most = 2000): S {
  const r = rng(setup.seed ^ 0x5bd1);
  let s = rules.setup(setup);
  const moves: Move[] = [];
  const count = Array(setup.players).fill(0);
  let misses = 0;
  while (!rules.result(s)) {
    const turn = rules.turn(s);
    assert.ok(turn.length, "nobody can move, but it isn't over");
    const seat = turn[Math.floor(r() * turn.length)];
    const m = guess(s, seat, r);
    const before = JSON.stringify(s);
    const next = rules.act(s, seat, m);
    assert.equal(JSON.stringify(s), before, "act changed what it was given");
    if (next === null) {
      assert.ok(++misses < 200_000, "no allowed move found");
      continue;
    }
    s = next;
    moves.push({ seat, n: ++count[seat], data: JSON.stringify(m) });
    assert.ok(moves.length <= most, `still going after ${most} moves`);
  }
  assert.deepEqual(rules.turn(s), [], "it's over, but someone may move");
  for (let i = 0; i < 5; i++) {
    const mixed = moves.map((m) => [r(), m] as const).sort((a, b) => a[0] - b[0]).map((x) => x[1]);
    assert.deepEqual(replay(rules, setup, mixed).state, s, "the order things arrive in matters");
  }
  // Nonsense from another app changes nothing and breaks nothing.
  for (const data of ["", "null", "[]", "{}", "-1", '"x"', "1e99", '{"x":-1}', "[[[]]]", "true"]) {
    const fresh = rules.setup(setup);
    for (let seat = 0; seat < setup.players; seat++) replay(rules, setup, [{ seat, n: 1, data }]);
    assert.deepEqual(rules.setup(setup), fresh);
  }
  return s;
}
export const setup = (seed: number, players = 2, opt: Setup["opt"] = {}): Setup => ({ seed, players, opt });
