// Every game there is. Rules, boards and questions are fetched when they're needed.
import type { Component } from "svelte";
import type { Options, Rules } from "./engine.ts";

export type Category = "party" | "words" | "board" | "cards" | "action";
export const CATEGORIES: [Category, string][] = [
  ["party", "Party"],
  ["words", "Words"],
  ["board", "Board games"],
  ["cards", "Cards and quick ones"],
  ["action", "Fast ones"],
];

export interface Option {
  key: string;
  label: string;
  /** What it can be; the first unless another is picked. */
  values: [string | number, string][];
}

export interface Game {
  id: string;
  name: string;
  blurb: string;
  cat: Category;
  min: number;
  max: number;
  /** Other names to find it by, and to type after a slash. */
  also: string[];
  options?: Option[];
  /** Question sets it draws from, without repeats in a chat (see deck.ts). */
  decks?: (opt: Options) => string[];
  /** How many it draws from each: rounds, and how many for one round. Without it, the
      `rounds` option and 1. */
  draws?: (opt: Options, players: number) => [number, number];
  /** Everyone has to be there at the same time. */
  live?: true;
  rules: () => Promise<{ rules: Rules<any, any>; score?: (s: any) => (string | number)[] }>;
  board: () => Promise<{ default: Component<any> }>;
}

const mode: Option = {
  key: "mode",
  label: "Mode",
  values: [["friends", "Friends"], ["family", "Family"], ["couples", "Couples"], ["adults", "18+"]],
};
const rounds = (...n: number[]): Option => ({ key: "rounds", label: "Rounds", values: n.map((x) => [x, String(x)]) });
const lang: Option = { key: "lang", label: "Words in", values: [["en", "English"], ["es", "Spanish"]] };
const asks = (...lists: string[]) => (o: Options) => lists.map((l) => `${o.mode}/${l}`);

const party = { cat: "party", min: 2, max: 10 } as const;
const duel = { min: 2, max: 2 } as const;

export const GAMES: Game[] = [
  { ...party, id: "truth", name: "Truth or Dare", blurb: "Answer it, or do it", also: ["tod", "dare", "truthordare"],
    options: [mode, rounds(10, 20, 40)], decks: asks("truth", "dare"),
    rules: () => import("./rules/truth.ts"), board: () => import("./boards/Truth.svelte") },
  { ...party, id: "rather", name: "Would You Rather", blurb: "Two choices, no way out", also: ["wyr", "wouldyourather"],
    options: [mode, rounds(10, 20, 40)], decks: asks("rather"),
    rules: () => import("./rules/choose.ts"), board: () => import("./boards/Choose.svelte") },
  { ...party, id: "never", name: "Never Have I Ever", blurb: "Own up to it", also: ["nhie", "neverhaveiever"],
    options: [mode, rounds(10, 20, 40)], decks: asks("never"),
    rules: () => import("./rules/choose.ts"), board: () => import("./boards/Choose.svelte") },
  { ...party, id: "likely", name: "Most Likely To", blurb: "Point at each other", also: ["mlt", "mostlikely"],
    options: [mode, rounds(10, 20, 40)], decks: asks("likely"),
    rules: () => import("./rules/choose.ts"), board: () => import("./boards/Choose.svelte") },
  { ...party, id: "pick", name: "This or That", blurb: "Quick picks: how alike are you?", also: ["thisorthat", "tot"],
    options: [mode, rounds(20, 10, 40)], decks: asks("pick"),
    rules: () => import("./rules/choose.ts"), board: () => import("./boards/Choose.svelte") },
  { ...party, id: "know", name: "How Well Do You Know Me?", blurb: "One answers, the others guess", also: ["knowme", "howwell"],
    options: [mode, rounds(6, 10, 20)], decks: asks("know"),
    rules: () => import("./rules/know.ts"), board: () => import("./boards/Know.svelte") },
  { ...party, id: "lie", name: "Two Truths and a Lie", blurb: "Spot the made-up one", also: ["2truths", "twotruths", "liar"],
    rules: () => import("./rules/lie.ts"), board: () => import("./boards/Lie.svelte") },

  { id: "word", name: "Word Duel", blurb: "Six tries to find the word", cat: "words", min: 2, max: 10, also: ["wordle", "wordlebattle"],
    options: [lang, { key: "words", label: "Words", values: [[3, "3"], [1, "1"], [5, "5"]] }], decks: (o) => [`word/${o.lang}`], draws: (o) => [Number(o.words), 1],
    rules: () => import("./rules/word.ts"), board: () => import("./boards/Word.svelte") },
  { id: "hangman", name: "Hangman", blurb: "Set a word, the other guesses letters", cat: "words", ...duel, also: ["guesstheword"],
    options: [rounds(2, 4, 6)],
    rules: () => import("./rules/hangman.ts"), board: () => import("./boards/Hangman.svelte") },
  { id: "grid", name: "Word Hunt", blurb: "Find words in the letters before time's up", cat: "words", min: 2, max: 10, also: ["boggle", "wordgrid"],
    options: [lang, { key: "minutes", label: "Time", values: [[2, "2 minutes"], [1, "1 minute"], [3, "3 minutes"]] }],
    rules: () => import("./rules/grid.ts"), board: () => import("./boards/Grid.svelte") },
  { id: "trivia", name: "Trivia", blurb: "Right and fast wins", cat: "words", min: 2, max: 10, also: ["quiz"],
    options: [
      { key: "topic", label: "About", values: [["mix", "Everything"], ["world", "World"], ["science", "Science"], ["fun", "Films and music"], ["games", "Games and tech"], ["life", "Food, sport and animals"]] },
      rounds(10, 20)],
    decks: (o) => [`trivia/${o.topic}`],
    rules: () => import("./rules/trivia.ts"), board: () => import("./boards/Trivia.svelte") },
  { id: "draw", name: "Draw and Guess", blurb: "Draw it, no letters allowed", cat: "words", min: 2, max: 10, also: ["pictionary", "skribbl", "sketch"],
    options: [{ key: "level", label: "Words", values: [["easy", "Easy"], ["hard", "Hard"]] }, { key: "turns", label: "Drawings each", values: [[2, "2"], [1, "1"], [3, "3"]] }],
    decks: (o) => [`draw/${o.level}`], draws: (o, players) => [players * Number(o.turns), 3],
    rules: () => import("./rules/draw.ts"), board: () => import("./boards/Draw.svelte") },

  { id: "four", name: "Four in a Row", blurb: "Drop discs, line up four", cat: "board", ...duel, also: ["connect4", "connectfour", "4inarow"],
    rules: () => import("./rules/four.ts"), board: () => import("./boards/Four.svelte") },
  { id: "tictactoe", name: "Tic-Tac-Toe", blurb: "Or nine boards at once", cat: "board", ...duel, also: ["ttt", "noughts", "xo"],
    options: [{ key: "kind", label: "Board", values: [["ultimate", "Nine boards"], ["classic", "Classic"]] }],
    rules: () => import("./rules/tictactoe.ts"), board: () => import("./boards/TicTacToe.svelte") },
  { id: "chess", name: "Chess", blurb: "The classic, all its rules", cat: "board", ...duel, also: [],
    rules: () => import("./rules/chess.ts"), board: () => import("./boards/Chess.svelte") },
  { id: "checkers", name: "Checkers", blurb: "Jump them all", cat: "board", ...duel, also: ["draughts", "damas"],
    rules: () => import("./rules/checkers.ts"), board: () => import("./boards/Checkers.svelte") },
  { id: "reversi", name: "Reversi", blurb: "Flip the board your way", cat: "board", ...duel, also: ["othello"],
    rules: () => import("./rules/reversi.ts"), board: () => import("./boards/Reversi.svelte") },
  { id: "sea", name: "Sea Battle", blurb: "Hide your ships, sink theirs", cat: "board", ...duel, also: ["battleship", "ships"],
    rules: () => import("./rules/sea.ts"), board: () => import("./boards/Sea.svelte") },
  { id: "dots", name: "Dots and Boxes", blurb: "Close a box, go again", cat: "board", min: 2, max: 4, also: ["boxes"],
    options: [{ key: "size", label: "Size", values: [[5, "5 × 5"], [3, "3 × 3"], [7, "7 × 7"]] }],
    rules: () => import("./rules/dots.ts"), board: () => import("./boards/Dots.svelte") },
  { id: "mancala", name: "Mancala", blurb: "Sow stones, fill your store", cat: "board", ...duel, also: ["kalah"],
    rules: () => import("./rules/mancala.ts"), board: () => import("./boards/Mancala.svelte") },
  { id: "pairs", name: "Pairs", blurb: "Remember where they were", cat: "board", min: 2, max: 6, also: ["memory", "concentration"],
    options: [{ key: "cards", label: "Cards", values: [[24, "24"], [16, "16"], [36, "36"]] }],
    rules: () => import("./rules/pairs.ts"), board: () => import("./boards/Pairs.svelte") },

  { id: "last", name: "Last Card", blurb: "Match color or number, get rid of them all", cat: "cards", min: 2, max: 10, also: ["uno", "crazyeights"],
    rules: () => import("./rules/last.ts"), board: () => import("./boards/Last.svelte") },
  { id: "dice", name: "Five Dice", blurb: "Three rolls, thirteen boxes", cat: "cards", min: 2, max: 6, also: ["yahtzee", "yatzy", "generala"],
    rules: () => import("./rules/dice.ts"), board: () => import("./boards/Dice.svelte") },
  { id: "rps", name: "Rock Paper Scissors", blurb: "Settle it", cat: "cards", ...duel, also: ["rockpaperscissors"],
    options: [{ key: "to", label: "First to", values: [[3, "3"], [1, "1"], [5, "5"]] }],
    rules: () => import("./rules/rps.ts"), board: () => import("./boards/Rps.svelte") },
  { id: "react", name: "Reaction Test", blurb: "Tap when it turns green", cat: "cards", min: 2, max: 10, also: ["reaction", "reflex"],
    rules: () => import("./rules/best.ts"), board: () => import("./boards/React.svelte") },
  { id: "merge", name: "Merge Race", blurb: "Slide and join: who gets further in 2 minutes?", cat: "cards", min: 2, max: 10, also: ["2048"],
    rules: () => import("./rules/best.ts"), board: () => import("./boards/Merge.svelte") },
  { id: "mines", name: "Mine Race", blurb: "The same field: who clears it first?", cat: "cards", min: 2, max: 10, also: ["minesweeper"],
    options: [{ key: "level", label: "Field", values: [["easy", "Easy"], ["medium", "Medium"], ["hard", "Hard"]] }],
    rules: () => import("./rules/best.ts"), board: () => import("./boards/Mines.svelte") },

  { id: "snake", name: "Snake Duel", blurb: "Don't hit anything", cat: "action", min: 2, max: 4, also: ["snakes", "tron"], live: true,
    options: [{ key: "to", label: "First to", values: [[3, "3"], [1, "1"], [5, "5"]] }],
    rules: () => import("./rules/rounds.ts"), board: () => import("./boards/Snake.svelte") },
  { id: "blocks", name: "Block Battle", blurb: "Clear lines, send them over", cat: "action", min: 2, max: 4, also: ["tetris", "stack"], live: true,
    options: [{ key: "to", label: "First to", values: [[1, "1"], [2, "2"], [3, "3"]] }],
    rules: () => import("./rules/rounds.ts"), board: () => import("./boards/Blocks.svelte") },
  { id: "pong", name: "Ping Pong", blurb: "Two bats and a ball", cat: "action", ...duel, also: ["tabletennis"], live: true,
    options: [{ key: "to", label: "First to", values: [[5, "5"], [3, "3"], [11, "11"]] }],
    rules: () => import("./rules/rounds.ts"), board: () => import("./boards/Pong.svelte") },
];

const byId = new Map(GAMES.map((g) => [g.id, g]));
export const gameOf = (id: string | undefined): Game | undefined => byId.get(id ?? "");

export const plain = (s: string) => s.toLowerCase().normalize("NFD").replace(/[^a-z0-9]+/g, "");

/** Games whose name, or another name for them, has `q` in it; those starting with it first. */
export function find(q: string): Game[] {
  const w = plain(q);
  const names = (g: Game) => [g.id, plain(g.name), ...g.also];
  const starts = (g: Game) => (names(g).some((n) => n.startsWith(w)) ? 0 : 1);
  return GAMES.filter((g) => names(g).some((n) => n.includes(w))).sort((a, b) => starts(a) - starts(b));
}

/** The first of each, unless `picked` has one of the others. */
export function options(g: Game, picked: Options = {}): Options {
  return Object.fromEntries(
    (g.options ?? []).map((o) => [o.key, (o.values.find(([v]) => v === picked[o.key]) ?? o.values[0])[0]]),
  );
}
