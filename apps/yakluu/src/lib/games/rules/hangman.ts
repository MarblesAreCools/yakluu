// Hangman: one sets a word or phrase, the other guesses its letters. They take turns.
import type { Rules } from "../engine.ts";

export const LETTERS = "abcdefghijklmnñopqrstuvwxyz";
export const LONGEST = 30;
export const LONGEST_HINT = 60;
/** The last of these ends the round. */
export const MISSES = 7;
/** For the one who set it, if it isn't found. */
export const FORFEIT = 3;

export type HangmanMove = { set: string; hint?: string } | { letter: string } | { word: string };

/** A round that's over. */
export interface End {
  setter: number;
  word: string;
  solved: boolean;
  points: number;
}
export interface Hangman {
  rounds: number;
  /** Empty while it's being set. */
  word: string;
  hint: string;
  /** Letters tried, folded, in order. */
  tried: string[];
  /** Whole guesses that were wrong. */
  wrong: string[];
  misses: number;
  points: number[];
  ends: End[];
}

/** One line, plain spaces and apostrophes, each letter one character. */
export const clean = (s: string) => s.normalize("NFC").replace(/[’‘`´]/g, "'").replace(/\s+/g, " ").trim();
/** Lowercase without accents, but ñ stays. */
export const fold = (s: string) => s.toLowerCase().replace(/[^ñ]/g, (c) => c.normalize("NFD")[0]);
/** Letters of English and Spanish, spaces, hyphens and apostrophes. */
export const isWord = (s: string) => s.length <= LONGEST && s === clean(s) && /^[a-zñáéíóúü' -]+$/i.test(s) && bare(s).length >= 2;
/** Only the letters that must be found. */
const bare = (s: string) => fold(s).replace(/[^a-zñ]/g, "");

export const setter = (s: Hangman) => s.ends.length % 2;

export const rules: Rules<Hangman, HangmanMove> = {
  setup: ({ opt }) => ({
    rounds: [2, 4, 6].includes(opt.rounds as number) ? (opt.rounds as number) : 2,
    word: "", hint: "", tried: [], wrong: [], misses: 0, points: [0, 0], ends: [],
  }),
  act(s, seat, m) {
    if (!rules.turn(s).includes(seat) || typeof m !== "object" || m === null) return null;
    if (["set", "letter", "word"].filter((k) => k in m).length !== 1) return null;
    if (!s.word) {
      if (!("set" in m) || !short(m.set) || (m.hint !== undefined && !short(m.hint))) return null;
      const [word, hint] = [clean(m.set), clean(m.hint ?? "")];
      return isWord(word) && hint.length <= LONGEST_HINT ? { ...s, word, hint } : null;
    }
    if ("letter" in m) {
      const { letter } = m;
      if (typeof letter !== "string" || letter.length !== 1 || !LETTERS.includes(letter) || s.tried.includes(letter)) return null;
      const tried = [...s.tried, letter];
      if (!bare(s.word).includes(letter)) return missed({ ...s, tried });
      return [...bare(s.word)].every((c) => tried.includes(c)) ? ended(s, true) : { ...s, tried };
    }
    if (!("word" in m) || !short(m.word)) return null;
    const word = clean(m.word);
    if (!isWord(word) || s.wrong.some((w) => bare(w) === bare(word))) return null;
    return bare(word) === bare(s.word) ? ended(s, true) : missed({ ...s, wrong: [...s.wrong, word] });
  },
  turn: (s) => (rules.result(s) ? [] : [s.word ? 1 - setter(s) : setter(s)]),
  result(s) {
    if (s.ends.length < s.rounds) return null;
    const [a, b] = s.points;
    return { win: a === b ? [] : [a > b ? 0 : 1] };
  },
};

export const score = (s: Hangman) => s.points;

const short = (x: unknown): x is string => typeof x === "string" && x.length <= 200;
const missed = (s: Hangman): Hangman => (s.misses + 1 < MISSES ? { ...s, misses: s.misses + 1 } : ended(s, false));

function ended(s: Hangman, solved: boolean): Hangman {
  const points = solved ? MISSES - s.misses : FORFEIT;
  const to = solved ? 1 - setter(s) : setter(s);
  return {
    ...s, word: "", hint: "", tried: [], wrong: [], misses: 0, points: s.points.map((p, i) => (i === to ? p + points : p)),
    ends: [...s.ends, { setter: setter(s), word: s.word, solved, points }],
  };
}
