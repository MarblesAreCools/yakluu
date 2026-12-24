// The words of Word Duel, in English and Spanish.
import { ALL, ANSWERS } from "./five.ts";

export const SIZE = 5;
export type Lang = keyof typeof ALL;
export const langOf = (x: unknown): Lang => (x === "es" ? "es" : "en");

/** Words to look for. */
export const answers = (lang: string): string[] => ANSWERS[langOf(lang)].match(/.{5}/g) ?? [];

/** Whether it counts as a try. */
export function known(lang: string, word: string): boolean {
  const all = ALL[langOf(lang)];
  let from = 0;
  let to = all.length / SIZE;
  while (from < to) {
    const mid = (from + to) >> 1;
    const w = all.slice(mid * SIZE, mid * SIZE + SIZE);
    if (w === word) return true;
    if (w < word) from = mid + 1;
    else to = mid;
  }
  return false;
}
