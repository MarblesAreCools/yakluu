// The word lists of Word Hunt: which words count, and the common ones among them.
import type { Lang } from "./answers.ts";

const LETTERS = "abcdefghijklmnopqrstuvwxyzñ";
const DIGITS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

export interface Words {
  has(word: string): boolean;
  /** Common ones of 4 to 8 letters. */
  good: string[];
}

export async function loadWords(lang: Lang): Promise<Words> {
  const { tree, good } = await (lang === "es" ? import("./hunt-es.ts") : import("./hunt-en.ts"));
  let last = "";
  return {
    has: (word) => inTree(tree, word),
    good: Array.from(good.matchAll(/(\d)(\D+)/g), ([, same, rest]) => (last = last.slice(0, Number(same)) + rest)),
  };
}

/** How the tree is written: see scripts/words.mjs. */
function inTree(tree: string, word: string): boolean {
  let at = 0;
  let ends = false;
  for (const [i, c] of [...word].entries()) {
    if (i && !at) return false;
    for (;;) {
      let x = 0;
      for (let k = 0; k < 4; k++) x = (x << 6) | DIGITS.indexOf(tree[at * 4 + k]);
      if (LETTERS[x & 31] === c) {
        ends = (x & 32) !== 0;
        at = x >> 7;
        break;
      }
      if (x & 64) return false;
      at++;
    }
  }
  return ends;
}
