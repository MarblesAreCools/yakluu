// The games in every chat: their moves, whose turn it is, and the one that's open.
import { api } from "../api";
import { app } from "../app.svelte";
import type { MessageView, MoveView } from "../types";
import type { Keep, Live } from "./board";
import { deal } from "./deck";
import { parseStart, replay, type Options, type Played, type Rules, type Start } from "./engine";
import { gameOf, type Game } from "./list";

/** A game as it stands. */
export interface View {
  m: MessageView;
  start: Start;
  /** Not there if this app doesn't know the game: it's older than theirs. */
  def: Game | undefined;
  /** My seat, or -1. */
  me: number;
  /** By seat; mine is "You". */
  names: string[];
  /** Null while the rules or the moves are on their way. */
  played: Played<unknown> | null;
  score: (string | number)[] | null;
}

type Loaded = Awaited<ReturnType<Game["rules"]>>;
const ADULTS = "yakluu.adults";
const KEPT = "yakluu.game.";
/** The last game begun here with each question set, by chat. */
const DECKS = "yakluu.decks";
/** Games this device remembers something about. */
const MOST_KEPT = 40;

class Games {
  private moves = $state.raw<Record<string, MoveView[]>>({});
  private rules = $state.raw<Record<string, Loaded>>({});
  /** The message of the game on screen, by chat: it's still there on coming back. */
  open = $state<Record<string, string>>({});
  /** The list of games: for this chat, at one game (to choose how to play it) or all. */
  picking = $state<{ chat: string; game?: string; opt?: Options } | null>(null);
  /** This device's owner said they're an adult and want the 18+ questions. */
  adults = $state(false);
  private asked = new Set<string>();
  private played = new Map<string, Played<unknown>>();
  private ears = new Map<string, Set<(from: string, data: unknown) => void>>();

  constructor() {
    this.adults = read(ADULTS) === "yes";
  }

  allowAdults() {
    this.adults = true;
    write(ADULTS, "yes");
  }

  /** Gets what's needed to say how a game stands. */
  load(m: MessageView) {
    const def = gameOf(parseStart(m.game)?.g);
    if (!def || this.asked.has(m.id)) return;
    this.asked.add(m.id);
    const again = () => this.asked.delete(m.id);
    if (!this.rules[def.id])
      def.rules().then((r) => (this.rules = { ...this.rules, [def.id]: r }), again);
    api.gameMoves(m.id).then((list) => {
      // Some may have come while this was on its way.
      this.moves = { ...this.moves, [m.id]: merge(list, this.moves[m.id] ?? []) };
    }, again);
  }

  /** The phone was away and missed some: get them again. */
  reload() {
    this.asked.clear();
    for (const list of Object.values(app.messages))
      for (const m of list) if (m.game && this.moves[m.id]) this.load(m);
  }

  moved(id: string, m: MoveView) {
    this.moves = { ...this.moves, [id]: merge(this.moves[id] ?? [], [m]) };
  }

  view(m: MessageView): View | null {
    const start = parseStart(m.game);
    if (!start) return null;
    const def = gameOf(start.g);
    const chat = app.chats.find((c) => c.key === m.contact);
    const mine = app.me?.key ?? "";
    const names = start.players.map((k) => {
      if (k === mine) return "You";
      return chat?.group ? app.personIn(chat.group, k).name : (app.contact(k)?.name ?? "Someone");
    });
    const loaded = def && this.rules[def.id];
    const moves = this.moves[m.id];
    const fits = !!def && start.players.length >= def.min && start.players.length <= def.max;
    const played = loaded && moves && fits && this.asked.has(m.id) ? this.play(m, start, loaded.rules, moves) : null;
    const score = played && loaded!.score ? loaded!.score(played.state) : null;
    return { m, start, def: fits ? def : undefined, me: start.players.indexOf(mine), names, played, score };
  }

  private play(m: MessageView, start: Start, rules: Rules<unknown, unknown>, moves: MoveView[]): Played<unknown> {
    const id = `${m.id}/${moves.length}`;
    let p = this.played.get(id);
    if (!p) {
      const seats = moves.map((x) => ({ seat: start.players.indexOf(x.who), n: x.n, data: x.data }));
      p = replay(rules, { seed: start.seed, players: start.players.length, opt: start.opt }, seats);
      if (this.played.size > 100) this.played.clear();
      this.played.set(id, p);
    }
    return p;
  }

  /** Games loaded in this chat that wait for me. */
  waiting(chat: string): MessageView[] {
    return (app.messages[chat] ?? []).filter((m) => {
      const v = m.game ? this.view(m) : null;
      // Fast ones don't wait for anyone.
      return !!v?.played && !v.def?.live && v.me >= 0 && v.played.turn.includes(v.me);
    });
  }

  async move(v: View, move: unknown): Promise<void> {
    const mine = (this.moves[v.m.id] ?? []).filter((x) => x.who === app.me?.key);
    const n = Math.max(0, ...mine.map((x) => x.n)) + 1;
    const data = JSON.stringify(move);
    await api.gameMove(v.m.id, n, data);
    this.moved(v.m.id, { who: app.me!.key!, n, data });
  }

  /** Begins a game and opens it. `players` are keys; who goes first is up to luck, unless `first` says. */
  async begin(chat: string, def: Game, picked: Options, players: string[], first?: string) {
    const seed = crypto.getRandomValues(new Int32Array(1))[0];
    const order = players
      .map((k) => [k === first ? -1 : crypto.getRandomValues(new Uint32Array(1))[0], k] as const)
      .sort((a, b) => a[0] - b[0])
      .map((x) => x[1]);
    const opt = def.decks ? await this.deal(chat, def, picked, seed) : picked;
    const start: Start = { g: def.id, seed, players: order, opt };
    const text = JSON.stringify(start);
    const m = await api.gameStart(chat, `🎮 Let's play ${def.name}!`, text);
    if (def.decks) this.dealt(chat, def, picked, text);
    app.upsert(m);
    this.picking = null;
    this.open[chat] = m.id;
  }

  /** Goes on with the questions where the chat's last game stopped, even if its message is gone. */
  private async deal(chat: string, def: Game, picked: Options, seed: number): Promise<Options> {
    const list = await api.gameList(chat);
    const known: string | undefined = JSON.parse(read(DECKS) ?? "{}")[`${chat}/${def.id}/${def.decks!(picked)}`];
    // Nobody can say how far it got: take it as played to the end.
    const gone = known && !list.some((g) => g.start === known) ? [{ id: "", start: known, moves: 2 * Number(parseStart(known)?.opt.rounds ?? 10) }] : [];
    return deal(def.id, picked, [...list, ...gone], seed);
  }

  private dealt(chat: string, def: Game, picked: Options, start: string) {
    const last = JSON.parse(read(DECKS) ?? "{}");
    write(DECKS, JSON.stringify({ ...last, [`${chat}/${def.id}/${def.decks!(picked)}`]: start }));
  }

  // Fast games.

  heard(id: string, from: string, data: string) {
    const ears = this.ears.get(id);
    if (!ears) return;
    try {
      const d = JSON.parse(data);
      for (const cb of [...ears]) cb(from, d);
    } catch {
      // Not from a game of ours.
    }
  }

  live(v: View): Live {
    const id = v.m.id;
    return {
      send: (data) => void api.gamePlay(id, JSON.stringify(data)).catch(() => {}),
      on: (cb) => {
        const ear = (from: string, data: unknown) => {
          const seat = v.start.players.indexOf(from);
          if (seat >= 0 && data !== null) cb(seat, data);
        };
        const set = this.ears.get(id) ?? new Set();
        this.ears.set(id, set.add(ear));
        return () => void set.delete(ear);
      },
    };
  }

  keep(id: string): Keep {
    const all = (): Record<string, unknown> => {
      try {
        return JSON.parse(read(KEPT + id) ?? "{}");
      } catch {
        return {};
      }
    };
    return {
      get: <T>(name: string) => all()[name] as T | undefined,
      set: (name, value) => {
        const old = read(`${KEPT}ids`)?.split(",") ?? [];
        if (!old.includes(id)) {
          for (const gone of old.slice(0, Math.max(0, old.length + 1 - MOST_KEPT))) drop(KEPT + gone);
          write(`${KEPT}ids`, [...old, id].slice(-MOST_KEPT).join());
        }
        write(KEPT + id, JSON.stringify({ ...all(), [name]: value }));
      },
    };
  }
}

function merge(a: MoveView[], b: MoveView[]): MoveView[] {
  const known = new Set(a.map((m) => `${m.who}/${m.n}`));
  return [...a, ...b.filter((m) => !known.has(`${m.who}/${m.n}`))];
}

function read(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function write(key: string, value: string) {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Private windows may refuse: it's only for comfort.
  }
}
function drop(key: string) {
  try {
    localStorage.removeItem(key);
  } catch {
    // As above.
  }
}

const list = new Intl.ListFormat("en", { type: "conjunction" });

/** "Your turn", "You won!", "Waiting for Sofía". */
export function statusText(v: View): string {
  if (!v.def) return "Update YaKluu to play this";
  if (!v.played) return "";
  const { result: r, turn } = v.played;
  if (r) {
    if (r.quit !== undefined) return r.quit === v.me ? "You gave up" : `${v.names[r.quit]} gave up${v.me >= 0 ? ": you won!" : ""}`;
    if (r.text) return r.text;
    if (!r.win.length || r.win.length === v.names.length) return "It's a draw";
    const names = r.win.map((s) => v.names[s]).sort((a, b) => Number(b === "You") - Number(a === "You"));
    return `${list.format(names.map((n, i) => (i && n === "You" ? "you" : n)))} won!`;
  }
  if (v.def.live) return `First to ${v.start.opt.to}`;
  if (turn.includes(v.me)) return "Your turn";
  return turn.length === 1 ? `${v.names[turn[0]]}'s turn` : `Waiting for ${list.format(turn.map((s) => v.names[s]))}`;
}

export const games = new Games();
