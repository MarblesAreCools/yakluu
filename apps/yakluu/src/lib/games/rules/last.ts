// Last Card: match the color or the number, and be the first with no cards left.
import { isIndex, rng, shuffled, type Rules } from "../engine.ts";

/** A card is a number from 0 to 107; these say what's on it. */
export const CARDS = 108;
/** 0 to 3, or 4 for the wild ones. */
export const color = (card: number) => (card < 100 ? Math.floor(card / 25) : 4);
/** 0 to 9, or one of these. */
export const kind = (card: number) => (card >= 104 ? WILD4 : card >= 100 ? WILD : card % 25 ? ((card % 25) - 1) % 12 + 1 : 0);
export const SKIP = 10;
export const TURN = 11;
export const TWO = 12;
export const WILD = 13;
export const WILD4 = 14;

export type LastMove =
  /** `color` for a wild one; `last`: "Last card!" was said with it. */
  | { play: number; color?: number; last?: boolean }
  | { draw: true }
  /** After drawing one that would fit. */
  | { pass: true };

/** Something that happened, for telling it. */
export interface Happened {
  seat: number;
  what: "play" | "draw" | "pass";
  card: number;
  /** The color it goes on with. */
  color: number;
  /** Who had to draw or lost their turn, or -1. */
  to: number;
  /** Down to one card and didn't say so: two more. */
  forgot: boolean;
}

export interface Last {
  seed: number;
  hands: number[][];
  /** The next one is at the end. */
  deck: number[];
  /** The top one is at the end. */
  pile: number[];
  color: number;
  dir: 1 | -1;
  next: number;
  /** Just drawn, and it fits: play it or pass. -1 if not. */
  drew: number;
  /** How often the pile was shuffled back in. */
  mixed: number;
  /** The last few. */
  log: Happened[];
}

const DEAL = 7;
const TOLD = 4;

export const rules: Rules<Last, LastMove> = {
  setup({ seed, players }) {
    const deck = shuffled(Array.from({ length: CARDS }, (_, i) => i), rng(seed, "deck"));
    const hands = Array.from({ length: players }, () => deck.splice(-DEAL));
    const first = deck.splice(deck.findLastIndex((c) => kind(c) < 10), 1);
    return { seed, hands, deck, pile: first, color: color(first[0]), dir: 1, next: 0, drew: -1, mixed: 0, log: [] };
  },
  act(s, seat, m) {
    if (rules.result(s) || seat !== s.next || typeof m !== "object" || m === null) return null;
    if (["play", "draw", "pass"].filter((k) => k in m).length !== 1) return null;
    const n: Last = { ...s, hands: s.hands.map((h) => [...h]), deck: [...s.deck], pile: [...s.pile], drew: -1 };
    const told = (h: Partial<Happened>) => (n.log = [...s.log, { seat, what: "play" as const, card: -1, color: n.color, to: -1, forgot: false, ...h }].slice(-TOLD));

    if ("pass" in m) {
      if (m.pass !== true || s.drew === -1) return null;
      n.next = after(n, 1);
      told({ what: "pass" });
      return n;
    }
    if ("draw" in m) {
      if (m.draw !== true || s.drew !== -1) return null;
      const got = take(n, seat, 1);
      if (got.length && allowed(n, got[0])) n.drew = got[0];
      else n.next = after(n, 1);
      told({ what: "draw" });
      return n;
    }

    const card = m.play;
    if (!isIndex(card, CARDS) || !s.hands[seat].includes(card) || !allowed(s, card)) return null;
    if (m.last !== undefined && typeof m.last !== "boolean") return null;
    const wild = color(card) === 4;
    if (wild && !isIndex(m.color, 4)) return null;
    n.hands[seat] = n.hands[seat].filter((c) => c !== card);
    n.pile.push(card);
    n.color = wild ? m.color! : color(card);
    const forgot = n.hands[seat].length === 1 && !m.last;
    if (forgot) take(n, seat, 2);

    const k = kind(card);
    if (k === TURN) n.dir = s.dir === 1 ? -1 : 1;
    const hit = k === SKIP || k === TWO || k === WILD4 || (k === TURN && s.hands.length === 2);
    const to = hit ? after(n, 1) : -1;
    // Nobody draws for the card that ends the game.
    if (n.hands[seat].length) take(n, to, k === TWO ? 2 : k === WILD4 ? 4 : 0);
    n.next = after(n, hit ? 2 : 1);
    told({ card, to, forgot });
    return n;
  },
  turn: (s) => (rules.result(s) ? [] : [s.next]),
  result(s) {
    const out = s.hands.findIndex((h) => !h.length);
    return out === -1 ? null : { win: [out] };
  },
};

export const score = (s: Last) => s.hands.map((h) => h.length);

/** May this one go on the pile? After drawing, only the one just drawn. */
export function allowed(s: Last, card: number): boolean {
  if (s.drew !== -1 && card !== s.drew) return false;
  return color(card) === 4 || color(card) === s.color || kind(card) === kind(s.pile.at(-1)!);
}

const after = (s: Last, steps: number) => {
  const n = s.hands.length;
  return (s.next + s.dir * steps + 2 * n) % n;
};

/** Up to `n` cards into a hand; changes `s`. Fewer if everyone's holding them all. */
function take(s: Last, seat: number, n: number): number[] {
  const got: number[] = [];
  while (got.length < n) {
    if (!s.deck.length) {
      s.deck = shuffled(s.pile.slice(0, -1), rng(s.seed, `mix${++s.mixed}`));
      s.pile = s.pile.slice(-1);
      if (!s.deck.length) break;
    }
    got.push(s.deck.pop()!);
  }
  if (got.length) s.hands[seat].push(...got);
  return got;
}
