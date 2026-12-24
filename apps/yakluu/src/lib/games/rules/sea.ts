// Sea Battle: both hide five ships, then take shots at each other's.
import { isIndex, type Rules } from "../engine.ts";

export const SIDE = 10;
export const CELLS = SIDE * SIDE;
export const SHIPS = [5, 4, 3, 3, 2];
/** The top or left end of each of SHIPS, and 1 if it points down. */
export type Fleet = [number, number][];
/** First the fleet, then the cells to shoot at. */
export type SeaMove = Fleet | number;
export interface Sea {
  /** By seat: the cells of each ship, or null until they're placed. */
  ships: (number[][] | null)[];
  /** By seat: the cells they shot at, in order. */
  shots: number[][];
  next: number;
}

export const rules: Rules<Sea, SeaMove> = {
  setup: () => ({ ships: [null, null], shots: [[], []], next: 0 }),
  act(s, seat, m) {
    if (!s.ships[seat]) {
      if (!fits(m)) return null;
      return { ...s, ships: s.ships.with(seat, m.map((at, i) => cellsOf(SHIPS[i], at)!)) };
    }
    const theirs = s.ships[1 - seat];
    if (!theirs || seat !== s.next || rules.result(s) || !isIndex(m, CELLS) || s.shots[seat].includes(m)) return null;
    const hit = theirs.some((ship) => ship.includes(m));
    return { ...s, shots: s.shots.with(seat, [...s.shots[seat], m]), next: hit ? seat : 1 - seat };
  },
  turn(s) {
    if (s.ships.includes(null)) return [0, 1].filter((seat) => !s.ships[seat]);
    return rules.result(s) ? [] : [s.next];
  },
  result(s) {
    const lost = [0, 1].find((seat) => sunk(s, seat).length === SHIPS.length);
    return lost === undefined ? null : { win: [1 - lost] };
  },
};

/** The numbers of this seat's ships that are gone. */
export const sunk = (s: Sea, seat: number) =>
  SHIPS.map((_, i) => i).filter((i) => s.ships[seat]?.[i].every((c) => s.shots[1 - seat].includes(c)));

/** Where a ship lies, or null if it sticks out. */
export function cellsOf(length: number, [at, down]: [number, number]): number[] | null {
  if ((down ? Math.floor(at / SIDE) : at % SIDE) + length > SIDE) return null;
  return Array.from({ length }, (_, i) => at + i * (down ? SIDE : 1));
}

/** A whole fleet, all on the board and none on top of another. */
export function fits(f: unknown): f is Fleet {
  if (!Array.isArray(f) || f.length !== SHIPS.length) return false;
  if (!f.every((x) => Array.isArray(x) && x.length === 2 && isIndex(x[0], CELLS) && isIndex(x[1], 2))) return false;
  const cells = f.map((x, i) => cellsOf(SHIPS[i], x));
  return !cells.includes(null) && new Set(cells.flat()).size === cells.flat().length;
}
