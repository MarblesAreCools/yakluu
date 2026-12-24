// Ping Pong: the ball flies by itself, and whoever it flies to says if they hit it, so
// a slow connection never takes a point. Everyone sees their own bat at the bottom (y = 0).
export const WIDE = 100;
export const LONG = 140;
export const BAT = 24;
export interface Ball {
  x: number;
  y: number;
  /** Per second. */
  vx: number;
  vy: number;
}

/** From the middle: to the one who sees it (`to` 0) or away from them (1). */
export function serve(r: () => number, to: 0 | 1): Ball {
  return { x: WIDE / 2, y: LONG / 2, vx: (r() - 0.5) * 60, vy: to ? 62 : -62 };
}

export function fly(b: Ball, secs: number): Ball {
  let x = b.x + b.vx * secs;
  let vx = b.vx;
  // Off the sides, as often as it takes.
  for (let i = 0; i < 20 && (x < 0 || x > WIDE); i++) {
    x = x < 0 ? -x : 2 * WIDE - x;
    vx = -vx;
  }
  return { x: Math.min(WIDE, Math.max(0, x)), y: b.y + b.vy * secs, vx, vy: b.vy };
}

/** `bat`: its left end. */
export const hits = (x: number, bat: number) => x >= bat - 2.5 && x <= bat + BAT + 2.5;

/** Off my bat: where it hit decides the angle, and each hit is a bit faster. */
export function bounce(b: Ball, bat: number): Ball {
  const off = (b.x - (bat + BAT / 2)) / (BAT / 2);
  const vy = Math.min(190, Math.abs(b.vy) * 1.06);
  // Never quite straight: that would go on forever.
  const vx = Math.max(-110, Math.min(110, off * 70 + b.vx * 0.35 || -4));
  return { x: b.x, y: 0, vx, vy };
}

/** The same ball as the other player sees it. */
export const flip = (b: Ball): Ball => ({ x: WIDE - b.x, y: LONG - b.y, vx: -b.vx, vy: -b.vy });

export function ballFrom(x: unknown): Ball | null {
  const b = x as Ball;
  return b && [b.x, b.y, b.vx, b.vy].every((n) => Number.isFinite(n) && Math.abs(n) < 1000) ? { x: b.x, y: b.y, vx: b.vx, vy: b.vy } : null;
}
