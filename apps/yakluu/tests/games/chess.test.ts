import { test } from "node:test";
import assert from "node:assert/strict";
import { fromFen, inCheck, legal, rules, step, type Chess, type ChessMove, type Position } from "../../src/lib/games/rules/chess.ts";
import { playOut, setup } from "./helpers.ts";

const sq = (n: string) => "abcdefgh".indexOf(n[0]) + (8 - Number(n[1])) * 8;
const mv = (m: string) => (m.length > 4 ? [sq(m), sq(m.slice(2)), m[4]] : [sq(m), sq(m.slice(2))]) as ChessMove;
function play(s: Chess, moves: string): Chess {
  for (const m of moves.split(" ")) {
    const next = rules.act(s, s.next, mv(m));
    assert.ok(next, m);
    s = next;
  }
  return s;
}
const start = () => rules.setup(setup(1));
const can = (s: Chess, m: string) => rules.act(s, s.next, mv(m)) !== null;

function perft(p: Position, depth: number): number {
  const moves = legal(p);
  return depth === 1 ? moves.length : moves.reduce((n, m) => n + perft(step(p, m), depth - 1), 0);
}

test("as many moves as there should be", () => {
  const s = start();
  assert.deepEqual([1, 2, 3, 4].map((d) => perft(s, d)), [20, 400, 8902, 197281]);
  const kiwi = fromFen("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq -");
  assert.deepEqual([1, 2, 3].map((d) => perft(kiwi, d)), [48, 2039, 97862]);
  assert.deepEqual([1, 2, 3, 4].map((d) => perft(fromFen("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - -"), d)), [14, 191, 2812, 43238]);
  assert.equal(perft(fromFen("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq -"), 3), 9467);
});

test("whole games", () => {
  const ends = new Set<string>();
  for (let seed = 0; seed < 24; seed++) {
    const s = playOut(rules, setup(seed), (s, _, r) => {
      const all = legal(s);
      return all[Math.floor(r() * all.length)];
    });
    ends.add(s.end);
  }
  assert.ok(ends.size > 1, [...ends].join());
});

test("checkmate", () => {
  const s = play(start(), "f2f3 e7e5 g2g4 d8h4");
  assert.deepEqual(rules.result(s), { win: [1] });
  assert.deepEqual(rules.turn(s), []);
  assert.ok(inCheck(s, 0));
  assert.equal(rules.act(s, 0, mv("a2a3")), null);
});

test("stalemate", () => {
  const t = play(fromFen("7k/8/5K2/8/6Q1/8/8/8 w - -"), "g4g6");
  assert.deepEqual(rules.result(t)!.win, []);
  assert.equal(t.end, "stalemate");
});

test("castling: not out of, through or into check, nor after moving", () => {
  const free = fromFen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq -");
  assert.ok(can(free, "e1g1") && can(free, "e1c1"));
  const done = play(free, "e1g1");
  assert.equal(done.cells.slice(56), "R....RK.");
  assert.equal(play(free, "e1c1").cells.slice(56), "..KR...R");
  assert.ok(!can(fromFen("r3k3/8/8/8/8/8/4r3/R3K2R w KQ -"), "e1g1"), "in check");
  assert.ok(!can(fromFen("4k3/8/8/8/8/8/5r2/4K2R w K -"), "e1g1"));
  assert.ok(!can(fromFen("4kr2/8/8/8/8/8/8/4K2R w K -"), "e1g1"), "through");
  assert.ok(!can(fromFen("4k1r1/8/8/8/8/8/8/4K2R w K -"), "e1g1"), "into");
  assert.ok(can(fromFen("1r2k3/8/8/8/8/8/8/R3K3 w Q -"), "e1c1"), "only the rook passes it");
  assert.ok(!can(play(free, "h1h2 a8b8 h2h1 b8a8"), "e1g1"), "the rook has moved");
  assert.ok(!can(play(fromFen("4k3/8/8/8/8/6n1/8/R3K2R b KQ -"), "g3h1"), "e1g1"), "the rook is gone");
});

test("en passant, only right away and not if it leaves the king in check", () => {
  const s = play(start(), "e2e4 a7a6 e4e5 d7d5");
  const t = play(s, "e5d6");
  assert.equal(t.cells[sq("d5")], ".");
  assert.equal(t.taken, "p");
  assert.ok(!can(play(s, "a2a3 a6a5"), "e5d6"));
  assert.ok(!can(play(fromFen("8/3p4/8/K3P2r/8/8/8/7k b - -"), "d7d5"), "e5d6"));
});

test("promotion needs a choice, and only then", () => {
  const s = fromFen("7k/P7/8/8/8/8/8/7K w - -");
  assert.ok(!can(s, "a7a8"));
  assert.ok(!can(s, "a7a8k"));
  assert.ok(!can(s, "h1g1q"));
  assert.equal(play(s, "a7a8n").cells[0], "N");
  assert.equal(rules.act(s, 0, [8, 0, "q", 1] as unknown as ChessMove), null);
});

test("the same position three times", () => {
  const s = play(start(), "g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1");
  assert.equal(rules.result(s), null);
  assert.equal(play(s, "f6g8").end, "repeat");
  // The first time castling was still possible, so it wasn't the same.
  const c = play(fromFen("4k2r/8/8/8/8/8/8/R3K3 w Qk -"), "a1b1 h8g8 b1a1 g8h8 a1b1 h8g8 b1a1 g8h8");
  assert.equal(c.end, "");
  assert.equal(play(c, "a1b1 h8g8").end, "repeat");
});

test("50 moves", () => {
  const s = { ...fromFen("4k3/7r/8/8/8/8/R7/4K3 w - -"), quiet: 98 };
  const t = play(s, "a2b2");
  assert.equal(t.end, "");
  assert.equal(play(t, "h7g7").end, "50");
  assert.equal(play({ ...fromFen("7k/8/6K1/8/8/8/8/R7 w - -"), quiet: 99 }, "a1a8").end, "mate");
});

test("too little to win with", () => {
  const after = (fen: string, m: string) => play(fromFen(fen), m).end;
  assert.equal(after("8/8/4k3/8/8/3p4/4K3/8 w - -", "e2d3"), "few");
  assert.equal(after("8/8/4k3/8/8/3p4/4K3/6N1 w - -", "e2d3"), "few");
  assert.equal(after("8/8/4k3/8/8/3p4/4K3/5NN1 w - -", "e2d3"), "");
  // Bishops: on the same color (c8 and f1 are both light), or not.
  assert.equal(after("2b5/8/4k3/8/8/3p4/4K3/5B2 w - -", "e2d3"), "few");
  assert.equal(after("5b2/8/4k3/8/8/3p4/4K3/5B2 w - -", "e2d3"), "");
});
