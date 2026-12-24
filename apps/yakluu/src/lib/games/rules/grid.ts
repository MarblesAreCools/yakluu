// Word Hunt: find words in a square of letters, going from neighbor to neighbor. Each player
// has their own time; what they found is their only move.
import { rng, shuffled, type Rules } from "../engine.ts";
import { answers, langOf, type Lang } from "../words/answers.ts";

export const SIDE = 4;
export const LEAST = 3;
/** The word lists have none that are longer. */
export const LONGEST = 8;
/** Words in a list: it has to fit in a move. */
export const MOST = 330;

export interface Grid {
  lang: Lang;
  letters: string[];
  /** What each seat found, once they're done. */
  lists: (string[] | null)[];
}

export const rules: Rules<Grid, string[]> = {
  setup: ({ seed, players, opt }) => ({ lang: langOf(opt.lang), letters: gridOf(seed, langOf(opt.lang)), lists: Array(players).fill(null) }),
  // Whether they're words is for the board to say, which has the lists.
  act(s, seat, words) {
    if (s.lists[seat] || !Array.isArray(words) || words.length > MOST || new Set(words).size !== words.length) return null;
    if (!words.every((w) => typeof w === "string" && w.length >= LEAST && w.length <= LONGEST && pathOf(s.letters, w))) return null;
    return { ...s, lists: s.lists.map((l, i) => (i === seat ? words : l)) };
  },
  turn: (s) => s.lists.flatMap((l, i) => (l ? [] : [i])),
  result(s) {
    if (s.lists.includes(null)) return null;
    const all = total(s);
    const best = Math.max(...all);
    return { win: all.flatMap((n, i) => (n === best ? [i] : [])) };
  },
};

/** Not before everyone's done. */
export const score = (s: Grid) => (s.lists.includes(null) ? s.lists.map(() => "") : total(s));

/** Found by more than one: they count for nobody. */
export function shared(s: Grid): Set<string> {
  const all = s.lists.flatMap((l) => l ?? []);
  return new Set(all.filter((w, i) => all.indexOf(w) !== i));
}
function total(s: Grid): number[] {
  const no = shared(s);
  return s.lists.map((l) => (l ?? []).reduce((sum, w) => sum + (no.has(w) ? 0 : points(w)), 0));
}
export const points = (word: string) => [1, 1, 2, 3, 5][word.length - LEAST] ?? 11;

export const near = (a: number, b: number) => a !== b && Math.abs((a % SIDE) - (b % SIDE)) <= 1 && Math.abs(Math.floor(a / SIDE) - Math.floor(b / SIDE)) <= 1;

/** Where a word's letters are, or null if there's no way. */
export function pathOf(letters: string[], word: string): number[] | null {
  if (!word) return null;
  // Most words miss a letter: that's quick to see.
  const left = [...letters];
  for (const c of word) {
    const i = left.indexOf(c);
    if (i < 0) return null;
    left.splice(i, 1);
  }
  const go = (path: number[]): number[] | null => {
    if (path.length === word.length) return path;
    for (let i = 0; i < letters.length; i++) {
      if (letters[i] !== word[path.length] || path.includes(i) || (path.length && !near(path[path.length - 1], i))) continue;
      const all = go([...path, i]);
      if (all) return all;
    }
    return null;
  };
  return go([]);
}

// Dice, one for each place. No Q: it's no use without a U beside it.
const DICE: Record<Lang, string[]> = {
  en: ["aaeeio", "aeiouy", "eeaoiu", "aeeiot", "eaiosu", "rstlnd", "rstlnm", "tnshrd", "lrstcp", "dgnrst", "bcmpfh", "ghklvw", "bdfmpt", "cklmnr", "bfjvwz", "ehnrsx"],
  es: ["aaeeoo", "aeioua", "aeoiae", "aeeoiu", "aoeias", "rsnlts", "rsndlc", "ntrsmd", "lrcstp", "dgnrsb", "bcmpfh", "ghjlvz", "bdmptr", "clmnrt", "fjgvñz", "aeoirs"],
};
/** A throw of the dice with enough to find: words of five letters say how rich it is. Always
    the same first 1000 of them: longer lists later mustn't change a game. */
export function gridOf(seed: number, lang: Lang): string[] {
  const key = `${lang}${seed}`;
  if (last.key === key) return last.letters;
  const r = rng(seed, "grid");
  const words = answers(lang).slice(0, 1000);
  let letters: string[] = [];
  let most = -1;
  for (let n = 0; n < 40 && most < ENOUGH; n++) {
    const throwing = shuffled(DICE[lang], r).map((die) => die[Math.floor(r() * 6)]);
    const count = words.filter((w) => pathOf(throwing, w)).length;
    if (count > most) [most, letters] = [count, throwing];
  }
  last = { key, letters };
  return letters;
}
const ENOUGH = 7;
/** A game is set up again after each move. */
let last: { key: string; letters: string[] } = { key: "", letters: [] };
