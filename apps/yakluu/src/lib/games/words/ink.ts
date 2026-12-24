// Drawings as text, small enough for a few moves.

/** The paper, in its own units. */
export const WIDE = 512;
export const HIGH = 384;
export const COLORS: [string, string][] = [
  ["Black", "#1f2430"], ["Red", "#e5484d"], ["Orange", "#f28c28"], ["Yellow", "#f5c518"], ["Green", "#2fa84f"], ["Blue", "#3b82f6"], ["Purple", "#8b5cf6"], ["Brown", "#8a5a3b"],
];
export const PAPER = "#fbfaf5";
/** Draws in the color of the paper. */
export const ERASER = COLORS.length;
export const SIZES = [4, 10, 22];

export interface Stroke {
  color: number;
  size: number;
  /** x, y, x, y… */
  points: number[];
}
export const colorOf = (s: Stroke) => COLORS[s.color]?.[1] ?? PAPER;
export const widthOf = (s: Stroke) => SIZES[s.size] * (s.color === ERASER ? 2 : 1);

const DIGITS = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
/** Strokes with a dot between them. */
export const isInk = (x: unknown, most: number): x is string => typeof x === "string" && x.length <= most && /^[A-Za-z0-9_.-]*$/.test(x);
/** The longest step from one point to the next: farther ones take some in between. */
const STEP = 31;

/** Each stroke: its pen (1 digit), where it starts (2 for x, 2 for y), then steps (1 for x, 1 for y). */
export const pack = (strokes: Stroke[]) =>
  strokes.map(({ color, size, points }) => {
    let [x, y] = points;
    let out = DIGITS[size * (ERASER + 1) + color] + DIGITS[x >> 6] + DIGITS[x & 63] + DIGITS[y >> 6] + DIGITS[y & 63];
    for (let i = 2; i < points.length; i += 2) {
      for (let n = steps(points[i] - x, points[i + 1] - y); n > 0; n--) {
        const dx = Math.round((points[i] - x) / n);
        const dy = Math.round((points[i + 1] - y) / n);
        x += dx;
        y += dy;
        out += DIGITS[dx + STEP] + DIGITS[dy + STEP];
      }
    }
    return out;
  }).join(".");
export const steps = (dx: number, dy: number) => Math.max(1, Math.ceil(Math.max(Math.abs(dx), Math.abs(dy)) / STEP));

/** It may come from another computer: what makes no sense is left out. */
export function unpack(text: string): Stroke[] {
  const strokes: Stroke[] = [];
  for (const one of text.split(".")) {
    const d = [...one].map((c) => DIGITS.indexOf(c));
    const size = Math.floor(d[0] / (ERASER + 1));
    if (d.length < 5 || d.includes(-1) || size >= SIZES.length) continue;
    let x = d[1] * 64 + d[2];
    let y = d[3] * 64 + d[4];
    const points = [x, y];
    for (let i = 5; i + 1 < d.length; i += 2) points.push((x += d[i] - STEP), (y += d[i + 1] - STEP));
    strokes.push({ color: d[0] % (ERASER + 1), size, points });
  }
  return strokes;
}

/** Without the points that hardly change the line. */
export function simplify(points: number[], off = 1.2): number[] {
  const keep = new Set([0, points.length / 2 - 1]);
  const todo = [[0, points.length / 2 - 1]];
  for (let part = todo.pop(); part; part = todo.pop()) {
    const [a, b] = part;
    const [ax, ay] = [points[a * 2], points[a * 2 + 1]];
    const [dx, dy] = [points[b * 2] - ax, points[b * 2 + 1] - ay];
    const len = dx * dx + dy * dy;
    let far = off;
    let at = -1;
    for (let i = a + 1; i < b; i++) {
      const [px, py] = [points[i * 2] - ax, points[i * 2 + 1] - ay];
      const t = len ? Math.max(0, Math.min(1, (px * dx + py * dy) / len)) : 0;
      const d = Math.hypot(px - t * dx, py - t * dy);
      if (d > far) [far, at] = [d, i];
    }
    if (at < 0) continue;
    keep.add(at);
    todo.push([a, at], [at, b]);
  }
  return [...keep].sort((a, b) => a - b).flatMap((i) => [points[i * 2], points[i * 2 + 1]]);
}

/** For an SVG path: a smooth line through the first `count` points. */
export function lineOf(points: number[], count = Infinity): string {
  const n = Math.min(points.length / 2, count);
  let d = `M${points[0]} ${points[1]}`;
  for (let i = 1; i < n - 1; i++) {
    const [x, y] = [points[i * 2], points[i * 2 + 1]];
    d += `Q${x} ${y} ${(x + points[i * 2 + 2]) / 2} ${(y + points[i * 2 + 3]) / 2}`;
  }
  // A single dot is a line to where it is.
  return `${d}L${points[n * 2 - 2]} ${points[n * 2 - 1]}`;
}
