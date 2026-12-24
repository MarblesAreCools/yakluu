import { test } from "node:test";
import assert from "node:assert/strict";
import { BOXES, FIVE, points, rules, total, upper, type Dice, type DiceMove } from "../../src/lib/games/rules/dice.ts";
import { playOut, setup } from "./helpers.ts";

const none = Array(13).fill(null);
const at = (name: string) => BOXES.indexOf(name);
const gives = (dice: number[], name: string, sheet: (number | null)[] = none) => points(dice, at(name), sheet);

test("what the boxes give", () => {
  assert.equal(BOXES.length, 13);
  assert.equal(gives([3, 3, 1, 3, 6], "Threes"), 9);
  assert.equal(gives([3, 3, 1, 3, 6], "Fours"), 0);
  assert.equal(gives([3, 3, 1, 3, 6], "Three of a kind"), 16);
  assert.equal(gives([3, 3, 1, 1, 6], "Three of a kind"), 0);
  assert.equal(gives([2, 2, 2, 2, 6], "Four of a kind"), 14);
  assert.equal(gives([2, 2, 2, 6, 6], "Four of a kind"), 0);
  assert.equal(gives([2, 6, 2, 6, 2], "Full house"), 25);
  assert.equal(gives([2, 2, 2, 2, 6], "Full house"), 0);
  assert.equal(gives([4, 1, 3, 2, 4], "Small straight"), 30);
  assert.equal(gives([1, 2, 3, 5, 6], "Small straight"), 0);
  assert.equal(gives([5, 3, 4, 6, 2], "Large straight"), 40);
  assert.equal(gives([5, 3, 4, 6, 2], "Small straight"), 30);
  assert.equal(gives([1, 2, 3, 4, 6], "Large straight"), 0);
  assert.equal(gives([5, 5, 5, 5, 5], "Five of a kind"), 50);
  assert.equal(gives([5, 5, 5, 5, 4], "Five of a kind"), 0);
  assert.equal(gives([5, 5, 5, 5, 4], "Chance"), 24);
});

test("one more five of a kind fits anywhere once its own boxes are full", () => {
  const sheet = [...none];
  assert.equal(gives([5, 5, 5, 5, 5], "Full house", sheet), 0);
  sheet[FIVE] = 0;
  assert.equal(gives([5, 5, 5, 5, 5], "Large straight", sheet), 0);
  sheet[at("Fives")] = 15;
  assert.deepEqual(["Full house", "Small straight", "Large straight"].map((n) => gives([5, 5, 5, 5, 5], n, sheet)), [25, 30, 40]);
});

/** Someone's turn, with these dice on the table. */
const table = (dice: number[], sheet = none, more: Partial<Dice> = {}): Dice => ({ ...rules.setup(setup(1)), dice, rolls: 1, sheets: [sheet, none], ...more });

test("+100 for each extra five of a kind, if the first gave 50", () => {
  const sheet = (n: number) => none.map((_, i) => (i === FIVE ? n : null));
  const five = [6, 6, 6, 6, 6];
  const after = rules.act(table(five, sheet(50)), 0, { box: at("Sixes") })!;
  assert.deepEqual(after.extra, [1, 0]);
  assert.equal(total(after, 0), 180);
  assert.deepEqual(rules.act(table(five, sheet(0)), 0, { box: at("Sixes") })!.extra, [0, 0]);
  assert.deepEqual(rules.act(table(five), 0, { box: FIVE })!.extra, [0, 0]);
});

test("35 more from 63 on in the upper part", () => {
  const sheet = (sixes: number) => [3, 6, 9, 12, 15, sixes, ...Array(7).fill(null)];
  assert.equal(upper(sheet(18)), 63);
  assert.equal(total(table([], sheet(18)), 0), 98);
  assert.equal(total(table([], sheet(12)), 0), 57);
});

test("three rolls; what's held stays", () => {
  let s = rules.setup(setup(3));
  assert.equal(rules.act(s, 0, { box: 0 }), null, "roll first");
  assert.equal(rules.act(s, 1, { hold: [] }), null, "not their turn");
  assert.equal(rules.act(s, 0, { hold: [0] }), null, "nothing to hold yet");
  s = rules.act(s, 0, { hold: [] })!;
  assert.ok(s.dice.length === 5 && s.dice.every((d) => d >= 1 && d <= 6));
  const first = s.dice;
  s = rules.act(s, 0, { hold: [1, 3] })!;
  assert.deepEqual([s.dice[1], s.dice[3]], [first[1], first[3]]);
  assert.equal(rules.act(s, 0, { hold: [0, 1, 2, 3, 4] }), null, "nothing left to roll");
  s = rules.act(s, 0, { hold: [] })!;
  assert.equal(rules.act(s, 0, { hold: [] }), null, "no fourth roll");
  s = rules.act(s, 0, { box: 12 })!;
  assert.equal(s.next, 1);
  assert.equal(s.rolls, 0);
  s = rules.act(rules.act(s, 1, { hold: [] })!, 1, { box: 12 })!;
  s = rules.act(s, 0, { hold: [] })!;
  assert.equal(rules.act(s, 0, { box: 12 }), null, "that box is taken");
});

test("the dice are fair enough", () => {
  const count = Array(7).fill(0);
  for (let i = 0; i < 2000; i++) for (const d of rules.act(rules.setup(setup(i)), 0, { hold: [] })!.dice) count[d]++;
  for (let d = 1; d <= 6; d++) assert.ok(Math.abs(count[d] - 10000 / 6) < 150, String(count));
});

test("nonsense is refused", () => {
  const s = table([1, 2, 3, 4, 5]);
  for (const m of [null, 1, {}, { hold: "1" }, { hold: [5] }, { hold: [1, 1] }, { hold: [0.5] }, { hold: Array(99).fill(1) }, { box: 13 }, { box: "1" }, { box: 1, hold: [] }])
    assert.equal(rules.act(s, 0, m as DiceMove) ?? null, null, JSON.stringify(m));
});

test("whole games", () => {
  for (let i = 0; i < 30; i++)
    for (const n of [2, 3, 6]) {
      const s = playOut<Dice, DiceMove>(rules, setup(i, n), (_s, _p, r) => (r() < 0.5 ? { hold: [0, 1, 2, 3, 4].filter(() => r() < 0.5) } : { box: Math.floor(r() * 13) }));
      const all = s.sheets.map((_, p) => total(s, p));
      assert.deepEqual(rules.result(s)!.win, all.flatMap((t, p) => (t === Math.max(...all) ? [p] : [])));
    }
});
