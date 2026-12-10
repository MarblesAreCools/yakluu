// Every standard emoji (Unicode Emoji 17.0), bundled with the app: names for
// search, skin tones, recently used, and which ones this device can draw.
import data from "unicode-emoji-json/data-by-group.json";

/** `v`: emoji version of the plain emoji; `tv`: of its toned forms (sometimes later). */
export type Emoji = { e: string; n: string; tone: boolean; v: number; tv: number };
export type Group = { name: string; icon: string; emojis: Emoji[] };

/** Core refuses reactions longer than this many bytes (MAX_EMOJI), and so does the partner's app. */
const MAX_REACTION_BYTES = 32;
const RECENT_KEY = "yakluu.emoji.recent";
const TONE_KEY = "yakluu.emoji.tone";
const RECENT_MAX = 24;
export const TONES = ["", "\u{1F3FB}", "\u{1F3FC}", "\u{1F3FD}", "\u{1F3FE}", "\u{1F3FF}"];
const ICONS = ["😀", "🧑", "🐻", "🍔", "✈️", "⚽", "💡", "💕", "🏁"];
const ZWJ = "‍";
const VS16 = "️";
/** Handshake takes a tone alone, but not as the link in "people holding hands". */
const HANDSHAKE = "\u{1F91D}";

type Raw = {
  name: string;
  emojis: { emoji: string; name: string; skin_tone_support: boolean; emoji_version: string; skin_tone_support_unicode_version?: string | null }[];
};

const all: Group[] = (data as Raw[]).map((g, i) => ({
  name: g.name,
  icon: ICONS[i] ?? g.emojis[0]!.emoji,
  emojis: g.emojis.map((x) => ({
    e: x.emoji,
    n: x.name,
    tone: x.skin_tone_support,
    v: parseFloat(x.emoji_version),
    tv: parseFloat(x.skin_tone_support_unicode_version ?? x.emoji_version),
  })),
}));

/** Code points that take a skin tone right after them. */
const toneBases = new Set<string>();
for (const g of all)
  for (const x of g.emojis) {
    const cps = [...x.e.replaceAll(VS16, "")];
    if (x.tone && cps.length === 1) toneBases.add(cps[0]!);
  }

/** `e` in skin tone `tone` (0 = as is): every person in a sequence gets it; a VS16 after a toned person goes. */
export function withTone(e: string, tone: number): string {
  const t = TONES[tone];
  if (!t) return e;
  const cps = [...e];
  const inSequence = e.includes(ZWJ);
  let out = "";
  let changed = false;
  for (let i = 0; i < cps.length; i++) {
    const c = cps[i]!;
    out += c;
    if (toneBases.has(c) && !(inSequence && c === HANDSHAKE)) {
      out += t;
      changed = true;
      if (cps[i + 1] === VS16) i++;
    }
  }
  return changed ? out : e;
}

// ---- What this device can draw ----

let max: number | null = null;

/** The newest emoji version this device's emoji font draws (older ones are taken as given). */
export function maxVersion(): number {
  const forced = (window as { __EMOJI_MAX_VERSION__?: number }).__EMOJI_MAX_VERSION__;
  if (typeof forced === "number") return forced;
  if (max !== null) return max;
  max = probe();
  return max;
}

function probe(): number {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const ctx = canvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return 99;
  ctx.font = '40px "Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji", sans-serif';
  ctx.textBaseline = "top";
  const ref = ctx.measureText("😀").width;
  // One sample per version, oldest first: the first one drawn as text (not a
  // single colour picture) marks where this device's emoji end.
  const samples = new Map<number, string>();
  for (const g of all) for (const x of g.emojis) if (x.v > 11 && !samples.has(x.v)) samples.set(x.v, x.e);
  let ok = 11;
  for (const [v, e] of [...samples].sort((a, b) => a[0] - b[0])) {
    if (!drawsAsOne(ctx, e, ref)) break;
    ok = v;
  }
  return ok;
}

/** Drawn as one colour picture: about one emoji wide (a split sequence is wider) and coloured (a missing glyph box is black). */
function drawsAsOne(ctx: CanvasRenderingContext2D, e: string, ref: number): boolean {
  if (!ref || ctx.measureText(e).width > ref * 1.5) return false;
  ctx.clearRect(0, 0, 64, 64);
  ctx.fillStyle = "#000";
  ctx.fillText(e, 0, 0);
  const px = ctx.getImageData(0, 0, 64, 64).data;
  for (let i = 0; i < px.length; i += 4) {
    const [r, g, b, a] = [px[i]!, px[i + 1]!, px[i + 2]!, px[i + 3]!];
    if (a > 0 && Math.max(r, g, b) - Math.min(r, g, b) > 40) return true;
  }
  return false;
}

/** The groups, with only emoji this device can draw. */
export function groups(): Group[] {
  const top = maxVersion();
  return all.map((g) => ({ ...g, emojis: g.emojis.filter((x) => x.v <= top) }));
}

const byEmoji = new Map<string, Emoji>();
for (const g of all) for (const x of g.emojis) byEmoji.set(x.e, x);

/** Emoji whose name has a word starting with every word of `q`. */
export function search(q: string): Emoji[] {
  const words = q.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  const top = maxVersion();
  const out: Emoji[] = [];
  for (const g of all)
    for (const x of g.emojis) {
      if (x.v > top) continue;
      const name = x.n.toLowerCase().split(/[\s:,-]+/);
      if (words.every((w) => name.some((n) => n.startsWith(w)))) out.push(x);
    }
  return out;
}

export function fitsReaction(e: string): boolean {
  return new TextEncoder().encode(e).length <= MAX_REACTION_BYTES;
}

// ---- Remembered choices ----

/** `x` as shown in skin tone `tone`: plain where this device can't draw its toned form. */
export function shown(x: Emoji, tone: number): string {
  return x.tone && x.tv <= maxVersion() ? withTone(x.e, tone) : x.e;
}

/** Recently used, newest first, as base emoji (the tone is applied when shown). */
export function recent(): Emoji[] {
  try {
    const list = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]") as unknown;
    if (!Array.isArray(list)) return [];
    const top = maxVersion();
    // Stored data may be damaged: unique, known, drawable, at most RECENT_MAX.
    return [...new Set(list.map(String))]
      .map((e) => byEmoji.get(e))
      .filter((x): x is Emoji => !!x && x.v <= top)
      .slice(0, RECENT_MAX);
  } catch {
    return [];
  }
}

export function remember(base: string) {
  const list = [base, ...recent().map((x) => x.e).filter((e) => e !== base)].slice(0, RECENT_MAX);
  try {
    localStorage.setItem(RECENT_KEY, JSON.stringify(list));
  } catch {
    // Storage full or blocked: recents just aren't kept.
  }
}

export function getTone(): number {
  const n = Number(localStorage.getItem(TONE_KEY) ?? 0);
  return Number.isInteger(n) && n >= 0 && n < TONES.length ? n : 0;
}

export function setTone(n: number) {
  try {
    localStorage.setItem(TONE_KEY, String(n));
  } catch {
    // Not kept; the choice still applies until the picker closes.
  }
}
