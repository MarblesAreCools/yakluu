// What a board (boards/*.svelte) gets from GameView.
import type { Result, Start } from "./engine.ts";

export interface BoardProps<S, M> {
  s: S;
  /** My seat, or -1 if I'm only watching. */
  me: number;
  /** By seat; mine is "You". */
  names: string[];
  start: Start;
  /** I may move now. */
  turn: boolean;
  over: Result | null;
  /** False if it didn't go through (it said why). */
  play: (m: M) => Promise<boolean>;
  live: Live;
  keep: Keep;
}

/** Notes between those who have the game open now, for fast games. Not kept; some may get lost. */
export interface Live {
  send(data: unknown): void;
  /** Until the function it returns is called. */
  on(cb: (seat: number, data: any) => void): () => void;
}

/** What this device remembers about the game: a draft, a clock. */
export interface Keep {
  get<T>(name: string): T | undefined;
  set(name: string, value: unknown): void;
}
