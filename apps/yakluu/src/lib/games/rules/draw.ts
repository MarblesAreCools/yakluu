// Draw and Guess: one draws a word, the others guess it, and then it's the next one's turn.
import { draw } from "../deck.ts";
import { isIndex, type Rules } from "../engine.ts";
import { words } from "../questions/draw.ts";
import { isInk } from "../words/ink.ts";

export const TRIES = 6;
/** Words to choose from. */
export const CHOICE = 3;
/** How long each part of a drawing is at most, and how many there are. */
export const PART = 3900;
export const PARTS = 10;

/** The drawer picks a word (which of the three) and sends the drawing in parts, the last one with `end`. The others guess. */
export type DrawMove = { w: number } | { d: string; end?: 1 } | { g: string };
export interface Drawing {
  word: string;
  parts: string[];
  sent: boolean;
  /** What each seat guessed. */
  tries: string[][];
}
export interface Draw {
  players: number;
  /** For each drawing of the game. Empty words if this app doesn't have them yet. */
  offers: string[][];
  /** Those that have begun. */
  drawings: Drawing[];
}

export const rules: Rules<Draw, DrawMove> = {
  setup({ players, opt }) {
    const list = words[opt.level === "hard" ? "hard" : "easy"];
    const turns = [1, 2, 3].includes(opt.turns as number) ? (opt.turns as number) : 2;
    const offers = Array.from({ length: players * turns }, (_, i) => Array.from({ length: CHOICE }, (_, k) => list[draw(opt, i * CHOICE + k)] ?? ""));
    return { players, offers, drawings: [] };
  },
  act(s, seat, m) {
    if (typeof m !== "object" || m === null || !rules.turn(s).includes(seat)) return null;
    const i = current(s);
    const d = s.drawings[i];
    const set = (now: Drawing): Draw => ({ ...s, drawings: [...s.drawings.slice(0, i), now] });
    if (!d) {
      if (!("w" in m) || !isIndex(m.w, CHOICE) || !s.offers[i][m.w]) return null;
      return set({ word: s.offers[i][m.w], parts: [], sent: false, tries: Array.from({ length: s.players }, () => []) });
    }
    if (!d.sent) {
      if (!("d" in m) || !isInk(m.d, PART)) return null;
      const sent = m.end === 1;
      return !sent && d.parts.length === PARTS - 1 ? null : set({ ...d, parts: [...d.parts, m.d], sent });
    }
    if (!("g" in m) || typeof m.g !== "string" || m.g.length > 40 || !forms(m.g).length || d.tries[seat].some((t) => isRight(t, m.g))) return null;
    return set({ ...d, tries: d.tries.map((t, k) => (k === seat ? [...t, m.g.trim()] : t)) });
  },
  turn(s) {
    const i = current(s);
    if (i === s.offers.length) return [];
    const d = s.drawings[i];
    return d?.sent ? guessers(s, i).filter((seat) => !settled(d, seat)) : [drawer(s, i)];
  },
  result(s) {
    if (current(s) < s.offers.length) return null;
    const all = score(s);
    const best = Math.max(...all);
    return { win: all.flatMap((n, seat) => (n === best ? [seat] : [])) };
  },
};

export const score = (s: Draw) => Array.from({ length: s.players }, (_, seat) => s.drawings.reduce((sum, _, i) => sum + points(s, i, seat), 0));

/** Which drawing it's at: how many are over. */
export function current(s: Draw): number {
  const last = s.drawings.length - 1;
  return last >= 0 && !isOver(s, last) ? last : last + 1;
}
export const isOver = (s: Draw, i: number) => !!s.drawings[i]?.sent && guessers(s, i).every((seat) => settled(s.drawings[i], seat));
export const drawer = (s: Draw, i: number) => i % s.players;
export const guessers = (s: Draw, i: number) => Array.from({ length: s.players }, (_, seat) => seat).filter((seat) => seat !== drawer(s, i));
export const got = (d: Drawing, seat: number) => isRight(d.tries[seat].at(-1) ?? "", d.word);
export const settled = (d: Drawing, seat: number) => d.tries[seat].length === TRIES || got(d, seat);
export function points(s: Draw, i: number, seat: number): number {
  const d = s.drawings[i];
  if (seat === drawer(s, i)) return 2 * guessers(s, i).filter((x) => got(d, x)).length;
  return got(d, seat) ? TRIES + 1 - d.tries[seat].length : 0;
}

/** Only the letters, as it is and without an s or es at the end. */
function forms(word: string): string[] {
  const w = word.toLowerCase().normalize("NFD").trim().replace(/^(a|an|the)\s+/, "").replace(/[^a-z0-9]/g, "");
  return [w, w.replace(/s$/, ""), w.replace(/es$/, "")].filter((x, i, all) => x && all.indexOf(x) === i);
}
export const isRight = (guess: string, word: string) => forms(guess).some((g) => forms(word).includes(g));
/** One letter off. */
export const isClose = (guess: string, word: string) => !isRight(guess, word) && forms(guess).some((g) => forms(word).some((w) => oneOff(g, w)));

function oneOff(a: string, b: string): boolean {
  if (a.length > b.length) [a, b] = [b, a];
  if (b.length - a.length > 1) return false;
  let i = 0;
  while (i < a.length && a[i] === b[i]) i++;
  return a.slice(a.length === b.length ? i + 1 : i) === b.slice(i + 1);
}
