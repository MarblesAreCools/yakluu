// Pairs: turn two cards, keep them if they're the same.
import { isIndex, rng, shuffled, type Rules } from "../engine.ts";

export const SYMBOLS = 18;
/** The card to turn. */
export type PairsMove = number;
export interface Pairs {
  /** The symbol on each. */
  cards: number[];
  /** Who has each, or -1 if it's still on the table. */
  taken: number[];
  /** The last ones turned: two that aren't the same stay until the next one is. */
  open: number[];
  next: number;
  players: number;
}

export const rules: Rules<Pairs, PairsMove> = {
  setup: ({ seed, players, opt }) => {
    const n = [16, 24, 36].includes(opt.cards as number) ? (opt.cards as number) : 24;
    const r = rng(seed, "pairs");
    const some = shuffled(Array.from({ length: SYMBOLS }, (_, i) => i), r).slice(0, n / 2);
    return { cards: shuffled([...some, ...some], r), taken: Array(n).fill(-1), open: [], next: 0, players };
  },
  act(s, seat, card) {
    if (seat !== s.next || !isIndex(card, s.cards.length) || s.taken[card] !== -1) return null;
    const first = s.open.length === 1 ? s.open[0] : -1;
    if (first === -1) return { ...s, open: [card] };
    if (card === first) return null;
    const open = [first, card];
    if (s.cards[first] !== s.cards[card]) return { ...s, open, next: (seat + 1) % s.players };
    return { ...s, open, taken: s.taken.map((t, i) => (open.includes(i) ? seat : t)) };
  },
  turn: (s) => (rules.result(s) ? [] : [s.next]),
  result(s) {
    if (s.taken.includes(-1)) return null;
    const n = score(s);
    return { win: n.flatMap((x, seat) => (x === Math.max(...n) ? [seat] : [])) };
  },
};

export const score = (s: Pairs) => Array.from({ length: s.players }, (_, seat) => s.taken.filter((t) => t === seat).length / 2);
