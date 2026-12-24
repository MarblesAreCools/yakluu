// Questions without repeats: a chat works its way through a shuffled set, game after
// game, and shuffles again when it runs out. Where it's got to is in each game's start,
// so everyone draws the same ones.
import { rng, shuffled, type Options, type Start } from "./engine.ts";
import { gameOf } from "./list.ts";
import type { GameItem } from "../types.ts";
import { parseStart } from "./engine.ts";

type Deck = readonly unknown[];

/** Only ever add to the end of a set: a start says how many it was shuffled with. */
export async function loadDeck(name: string): Promise<Deck> {
  const [set, list] = name.split("/");
  switch (set) {
    case "friends": return (await import("./questions/friends.ts")).set[list as "truth"] ?? [];
    case "family": return (await import("./questions/family.ts")).set[list as "truth"] ?? [];
    case "couples": return (await import("./questions/couples.ts")).set[list as "truth"] ?? [];
    case "adults": return (await import("./questions/adults.ts")).set[list as "truth"] ?? [];
    case "word": return (await import("./words/answers.ts")).answers(list);
    case "trivia": return (await import("./questions/trivia.ts")).topic(list);
    case "draw": return (await import("./questions/draw.ts")).words[list as "easy"] ?? [];
    default: return [];
  }
}

/** What a new game of `g` starts with: after the questions `before` (the chat's games, newest
    first) got to. */
export async function deal(g: string, opt: Options, before: GameItem[], seed: number): Promise<Options> {
  const names = gameOf(g)?.decks?.(opt) ?? [];
  if (!names.length) return opt;
  const lens = (await Promise.all(names.map(loadDeck))).map((d) => d.length);
  let key = seed;
  let at = 0;
  for (const b of before) {
    const s = parseStart(b.start);
    if (!s || !Number.isSafeInteger(s.opt.key) || !Number.isSafeInteger(s.opt.at) || s.g !== g || s.opt.lens !== lens.join() || gameOf(g)!.decks!(s.opt).join() !== names.join()) continue;
    // One player may have made all the moves, one for each question, and be looking at
    // the next. Better to skip a few than to ask one twice.
    const [rounds, each] = gameOf(g)!.draws?.(s.opt, s.players.length) ?? [Number(s.opt.rounds), 1];
    const end = Number(s.opt.at) + (b.moves ? Math.min(b.moves + 1, rounds) * each : 0);
    if (at === 0 && key === seed) key = Number(s.opt.key);
    if (Number(s.opt.key) === key) at = Math.max(at, end || 0);
  }
  return { ...opt, key, at, lens: lens.join() };
}

/** Where question number `i` (from 0) of a game's deck `d` is in its set. */
export function draw(opt: Options, i: number, d = 0): number {
  const len = Number(String(opt.lens).split(",")[d]) || 0;
  if (len < 1 || len > 100_000) return -1;
  const n = Number(opt.at) + i;
  return pile(Number(opt.key), d, Math.floor(n / len), len)[n % len] ?? -1;
}

/** Null if this app has fewer questions than the one that began the game: it's older. */
export async function loadDecks(start: Start): Promise<Deck[] | null> {
  const names = gameOf(start.g)?.decks?.(start.opt) ?? [];
  const all = await Promise.all(names.map(loadDeck));
  const lens = String(start.opt.lens).split(",").map(Number);
  return all.every((d, i) => d.length > 0 && d.length >= lens[i]) ? all : null;
}

const piles = new Map<string, number[]>();
function pile(key: number, d: number, time: number, len: number): number[] {
  const id = `${key}/${d}/${time}/${len}`;
  let p = piles.get(id);
  if (!p) {
    if (piles.size > 40) piles.clear();
    piles.set(id, (p = shuffled(Array.from({ length: len }, (_, i) => i), rng(key, `${d}/${time}`))));
  }
  return p;
}
