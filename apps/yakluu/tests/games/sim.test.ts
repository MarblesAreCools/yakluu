import { test } from "node:test";
import assert from "node:assert/strict";
import * as snake from "../../src/lib/games/sim/snake.ts";
import * as blocks from "../../src/lib/games/sim/blocks.ts";
import * as pong from "../../src/lib/games/sim/pong.ts";
import { rng } from "../../src/lib/games/engine.ts";

test("snakes move, eat, grow and crash", () => {
  let g = snake.begin(1, 2);
  assert.equal(g.snakes.length, 2);
  const len = g.snakes[0].body.length;
  g = { ...g, food: [snake.step(g.snakes[0].body[0], g.snakes[0].dir)] };
  g = snake.tick(g, [null, null]);
  assert.equal(g.snakes[0].body.length, len + 1);
  assert.ok(g.food.length >= 1);
  // Straight on: into the wall in the end.
  for (let i = 0; i < 40 && !snake.over(g); i++) g = snake.tick(g, [null, null]);
  assert.ok(snake.over(g));
});

test("a snake can't turn back into itself", () => {
  const g = snake.begin(1, 2);
  const back = ((g.snakes[0].dir + 2) % 4) as snake.Dir;
  assert.equal(snake.tick(g, [back, null]).snakes[0].dir, g.snakes[0].dir);
});

test("head to head, both are out", () => {
  let g = snake.begin(1, 2);
  g = { ...g, food: [], snakes: [{ dir: 1, alive: true, body: [[5, 5], [4, 5]] }, { dir: 3, alive: true, body: [[7, 5], [8, 5]] }] };
  g = snake.tick(g, [null, null]);
  assert.ok(snake.over(g));
  assert.equal(snake.winner(g), -1);
});

test("a round of snake survives the trip", () => {
  let g = snake.begin(3, 4);
  const r = rng(5);
  for (let i = 0; i < 25; i++) {
    const back = snake.unpack(snake.pack(g));
    assert.deepEqual(back, g);
    g = snake.tick(g, g.snakes.map(() => (r() < 0.3 ? (Math.floor(r() * 4) as snake.Dir) : null)));
  }
  for (const bad of [null, 5, {}, { f: "x" }, { f: [], s: ["1,1,9,1:zz"] }]) assert.equal(snake.unpack(bad), null);
});

test("blocks fall, land and clear lines", () => {
  let g = blocks.begin(1);
  const seen = new Set<number>();
  for (let i = 0; i < 7; i++) seen.add(blocks.pieceAt(1, i));
  assert.equal(seen.size, 7, "every piece comes once in seven");
  const y = g.y;
  g = blocks.fall(g).g;
  assert.equal(g.y, y + 1);
  const d = blocks.drop(blocks.begin(1));
  assert.equal(d.g.cells.filter(Boolean).length, 4);
  assert.equal(d.g.n, 1);
  // A row that's full but for where the piece lands.
  const bar = { ...blocks.begin(1), piece: 0, turn: 0, x: 3, y: 0 };
  const cells = bar.cells.map((c, i) => (Math.floor(i / blocks.W) === blocks.H - 1 && (i % blocks.W < 3 || i % blocks.W > 6) ? 1 : c));
  const hit = blocks.drop({ ...bar, cells });
  assert.equal(hit.lines, 1);
  assert.ok(hit.g.cells.every((c) => c === 0));
});

test("sent rows push the stack up, and end it at the top", () => {
  let g = blocks.begin(1);
  g = blocks.drop({ ...g, due: 2 }).g;
  assert.equal(g.due, 0);
  const row = g.cells.slice(-blocks.W);
  assert.equal(row.filter((c) => c === 0).length, 1);
  for (let i = 0; i < 60 && !g.out; i++) g = blocks.drop(g).g;
  assert.ok(g.out, "piling up in the middle ends it");
  assert.deepEqual(blocks.drop(g).g, g);
});

test("turning near a wall moves the piece in", () => {
  let g = { ...blocks.begin(1), piece: 0, turn: 1, y: 5, x: 0 };
  while (blocks.move(g, -1) !== g) g = blocks.move(g, -1);
  const t = blocks.turn(g, 1);
  assert.notEqual(t, g);
  assert.ok(blocks.at(t).every(([x]) => x >= 0 && x < blocks.W));
});

test("the ball bounces off the sides and comes to the line", () => {
  const b = pong.serve(rng(2), 0);
  let p = b;
  let t = 0;
  while (p.y > 0 && t < 20) {
    p = pong.fly(p, 0.05);
    t += 0.05;
    assert.ok(p.x >= 0 && p.x <= pong.WIDE);
  }
  assert.ok(t < 20);
  // Seen from the other side, and back.
  assert.deepEqual(pong.flip(pong.flip(b)), b);
  const back = pong.bounce({ ...b, x: 50, y: 0, vx: 0, vy: -60 }, 50 - pong.BAT / 2);
  assert.ok(back.vy > 60 && back.vx < 0);
  assert.equal(pong.hits(50, 50), true);
  assert.equal(pong.hits(50, 50 + pong.BAT), false);
});
