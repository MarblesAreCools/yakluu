// What can be typed after a slash.
import { find, GAMES, plain, type Game } from "./list.ts";
import type { Options } from "./engine.ts";

export interface Command {
  /** Without the slash. */
  name: string;
  hint: string;
  sign?: string;
  game?: Game;
}

const TOYS: Command[] = [
  { name: "games", hint: "All the games", sign: "🎮" },
  { name: "flip", hint: "Flip a coin", sign: "🪙" },
  { name: "roll", hint: "Roll dice: /roll, /roll 20, /roll 3d6", sign: "🎲" },
  { name: "choose", hint: "Let luck decide: /choose pizza, sushi, tacos", sign: "🤔" },
  { name: "8ball", hint: "Ask it anything: /8ball will I win?", sign: "🎱" },
  { name: "shrug", hint: "¯\\_(ツ)_/¯", sign: "🤷" },
  { name: "tableflip", hint: "(╯°□°)╯︵ ┻━┻", sign: "😤" },
];
const all: Command[] = [...TOYS, ...GAMES.map((game) => ({ name: game.id, hint: `${game.name}: ${game.blurb.toLowerCase()}`, game }))];

/** What fits what's in the message box so far; nothing if it isn't a command. */
export function suggestions(text: string): Command[] {
  const m = /^\/([a-z0-9]*)$/i.exec(text);
  if (!m) return [];
  if (!m[1]) return all;
  const q = plain(m[1]);
  const toys = TOYS.filter((c) => c.name.startsWith(q));
  return [...toys, ...find(q).map((g) => all.find((c) => c.game === g)!)];
}

export type Action = { say: string } | { open: true } | { game: Game; opt: Options } | { error: string };

const BALL = [
  "Yes.", "Definitely.", "Without a doubt.", "I'd bet on it.", "Looks good.", "The signs say yes.",
  "Ask again later.", "Hard to say.", "Better not tell you now.", "Ask me when I've had a coffee.",
  "Don't count on it.", "No.", "Very doubtful.", "Not in this lifetime.", "My sources say no.",
];

/** What a command does, or null if `text` is just a message. */
export function run(text: string, luck: () => number = Math.random): Action | null {
  const m = /^\/([a-z0-9]+)(?:\s+([\s\S]*))?$/i.exec(text.trim());
  if (!m) return null;
  const [name, rest] = [m[1].toLowerCase(), (m[2] ?? "").trim()];
  const one = <T>(l: T[]) => l[Math.floor(luck() * l.length)];
  switch (name) {
    case "games": return { open: true };
    case "flip":
    case "coin": return { say: `🪙 ${one(["Heads", "Tails"])}!` };
    case "roll": {
      const r = /^(?:(\d*)d)?(\d+)$/i.exec(rest || "6");
      const [n, sides] = [Number(r?.[1] || 1), Number(r?.[2])];
      if (!r || n < 1 || n > 20 || sides < 2 || sides > 1000) return { error: "Try /roll, /roll 20 or /roll 3d6." };
      const got = Array.from({ length: n }, () => 1 + Math.floor(luck() * sides));
      const what = `${n > 1 ? n : ""}d${sides}`;
      return { say: `🎲 ${what}: ${got.join(" + ")}${n > 1 ? ` = ${got.reduce((a, b) => a + b, 0)}` : ""}` };
    }
    case "choose": {
      const from = rest.split(/\s*,\s*|\s+or\s+/i).filter(Boolean);
      if (from.length < 2) return { error: "Give at least two, with commas: /choose pizza, sushi" };
      return { say: `🤔 ${from.join(", ")}? I say: ${one(from)}` };
    }
    case "8ball": return rest ? { say: `🎱 “${rest}”\n${one(BALL)}` } : { error: "Ask it something: /8ball will I win?" };
    case "shrug": return { say: `${rest} ¯\\_(ツ)_/¯`.trim() };
    case "tableflip": return { say: `${rest} (╯°□°)╯︵ ┻━┻`.trim() };
  }
  const game = GAMES.find((g) => g.id === name || g.also.includes(name) || plain(g.name) === name);
  if (!game) return null;
  // "/truth couples 20": each word may be one of the game's options.
  const opt: Options = {};
  for (const w of rest.split(/\s+/).map(plain).filter(Boolean)) {
    const o = game.options?.find((x) => !(x.key in opt) && x.values.some(([v, label]) => plain(String(v)) === w || plain(label).startsWith(w)));
    const v = o?.values.find(([v, label]) => plain(String(v)) === w || plain(label).startsWith(w));
    if (!o || !v) return { error: `${game.name} doesn't know “${w}”.${game.options ? ` Try ${game.options[0].values.map((x) => x[1]).join(", ")}.` : ""}` };
    opt[o.key] = v[0];
  }
  return { game, opt };
}
