// Truth or Dare: around the table, pick one, then answer it, do it, or skip.
import type { Rules } from "../engine.ts";

export type Kind = "truth" | "dare";
export const LONGEST = 600;
/** `done`: what they said; empty if they said it out loud. */
export type TruthMove = { pick: Kind } | { done: string } | { skip: true };
export interface Turn {
  seat: number;
  kind: Kind;
  /** Which question of that kind, from 0, in this game. */
  q: number;
  /** Null if it was skipped. */
  said: string | null;
}
export interface Truth {
  rounds: number;
  players: number;
  log: Turn[];
  now: { kind: Kind; q: number } | null;
}

export const rules: Rules<Truth, TruthMove> = {
  setup: ({ players, opt }) => ({ rounds: count(opt.rounds), players, log: [], now: null }),
  act(s, seat, m) {
    if (s.log.length >= s.rounds || seat !== s.log.length % s.players) return null;
    if (!s.now) {
      if (!("pick" in m) || (m.pick !== "truth" && m.pick !== "dare")) return null;
      return { ...s, now: { kind: m.pick, q: s.log.filter((t) => t.kind === m.pick).length } };
    }
    let said: string | null;
    if ("skip" in m && m.skip === true) said = null;
    else if ("done" in m && typeof m.done === "string" && m.done.length <= LONGEST) said = m.done.trim();
    else return null;
    return { ...s, log: [...s.log, { seat, ...s.now, said }], now: null };
  },
  turn: (s) => (s.log.length < s.rounds ? [s.log.length % s.players] : []),
  result: (s) => (s.log.length < s.rounds ? null : { win: [], text: "All rounds played" }),
};

/** What was answered or done. */
export const score = (s: Truth) => Array.from({ length: s.players }, (_, i) => s.log.filter((t) => t.seat === i && t.said !== null).length);

/** Rounds in a party game: what another app says, within reason. */
export const count = (x: unknown): number => (Number.isInteger(x) && (x as number) >= 1 && (x as number) <= 100 ? (x as number) : 10);
