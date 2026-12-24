// Word Duel: everyone looks for the same words, six tries each, at their own pace.
import { draw } from "../deck.ts";
import type { Rules } from "../engine.ts";
import { answers, known, langOf, SIZE, type Lang } from "../words/answers.ts";

export const TRIES = 6;
export interface Word {
  lang: Lang;
  /** What they look for. Empty if this app doesn't have the word yet. */
  words: string[];
  /** By seat, then by word. */
  tries: string[][][];
}

export const rules: Rules<Word, string> = {
  setup({ players, opt }) {
    const lang = langOf(opt.lang);
    const list = answers(lang);
    const count = [1, 3, 5].includes(opt.words as number) ? (opt.words as number) : 3;
    return {
      lang,
      words: Array.from({ length: count }, (_, i) => list[draw(opt, i)] ?? ""),
      tries: Array.from({ length: players }, () => Array.from({ length: count }, () => [])),
    };
  },
  act(s, seat, word) {
    const w = at(s, seat);
    if (w === s.words.length || !s.words[w]) return null;
    if (typeof word !== "string" || word.length !== SIZE || !known(s.lang, word)) return null;
    const mine = s.tries[seat].map((t, i) => (i === w ? [...t, word] : t));
    return { ...s, tries: s.tries.map((t, i) => (i === seat ? mine : t)) };
  },
  turn: (s) => s.tries.flatMap((_, seat) => (at(s, seat) < s.words.length ? [seat] : [])),
  result(s) {
    if (rules.turn(s).length) return null;
    const points = score(s);
    const best = Math.max(...points);
    return { win: points.flatMap((p, seat) => (p === best ? [seat] : [])) };
  },
};

/** Only words everyone's done with: it would say how they went. */
export const score = (s: Word) => s.tries.map((_, seat) => s.words.reduce((sum, _, w) => sum + (s.tries.every((_, x) => done(s, x, w)) ? points(s, seat, w) : 0), 0));

/** The word a seat is at; after the last, how many there are. */
export function at(s: Word, seat: number): number {
  const w = s.words.findIndex((_, i) => !done(s, seat, i));
  return w < 0 ? s.words.length : w;
}
export const found = (s: Word, seat: number, w: number) => s.tries[seat][w].includes(s.words[w]);
export const done = (s: Word, seat: number, w: number) => s.tries[seat][w].length === TRIES || found(s, seat, w);
export const points = (s: Word, seat: number, w: number) => (found(s, seat, w) ? TRIES + 1 - s.tries[seat][w].length : 0);

/** For each letter: 2 in its place, 1 somewhere else in the word, 0 not there (or not that often). */
export function marks(guess: string, word: string): number[] {
  const out: number[] = [...guess].map((c, i) => (word[i] === c ? 2 : 0));
  const left = [...word].filter((_, i) => out[i] !== 2);
  [...guess].forEach((c, i) => {
    const k = out[i] === 2 ? -1 : left.indexOf(c);
    if (k < 0) return;
    out[i] = 1;
    left.splice(k, 1);
  });
  return out;
}
