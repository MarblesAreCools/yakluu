// The vault: files people share with each other, and the lines about them in chats.
import { api } from "./api";
import { isWeb } from "./transport";
import type { LiveFolder, VaultItem, VaultLine } from "./types";

/** One file with its versions, newest first. */
export interface VaultFile {
  key: string;
  newest: VaultItem;
  older: VaultItem[];
}

/** A row of the page: a file, or a top folder with what's in it. */
export interface VaultEntry {
  key: string;
  name: string;
  /** Set when it's a folder. */
  folder: boolean;
  files: VaultFile[];
  newest: VaultItem;
}

/** Text to compare in searches: no case, no accents. */
export const plain = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

/** The bytes are on this computer. */
export const here = (i: VaultItem) => i.state === "local" || i.state === "done";

/** Adding a file again to the same folder makes a new version of it. */
export function versions(items: VaultItem[]): VaultFile[] {
  const files = new Map<string, VaultFile>();
  for (const i of items) {
    // In a live folder both of us make versions of the same file.
    const key = [i.contact, i.live ?? i.mine, i.folder, i.name].join("\n");
    const f = files.get(key);
    if (f) f.older.push(i);
    else files.set(key, { key, newest: i, older: [] });
  }
  return [...files.values()];
}

/** Files as rows, newest first, those in folders under their top folder. */
export function entries(files: VaultFile[]): VaultEntry[] {
  const out = new Map<string, VaultEntry>();
  for (const f of files) {
    const i = f.newest;
    const top = i.folder.split("/")[0];
    const key = top ? [i.contact, i.mine, top].join("\n") : f.key;
    const e = out.get(key);
    if (e) e.files.push(f);
    else out.set(key, { key, name: top || i.name, folder: !!top, files: [f], newest: i });
  }
  return [...out.values()];
}

/** A file that hasn't moved for this long isn't shown as moving. */
const QUIET_MS = 10_000;

class Vault {
  items = $state.raw<VaultItem[]>([]);
  live = $state.raw<LiveFolder[]>([]);
  /** What was added, per chat. */
  lines = $state<Record<string, VaultLine[]>>({});
  /** Files on their way, by item id. */
  progress = $state<Record<string, { done: number; total: number }>>({});
  /** New since the page was last open; kept while it stays open. */
  fresh = $state.raw<Set<string>>(new Set());
  /** The page is on screen. */
  private shown = false;
  /** When each progress was last heard of. */
  private stale: Record<string, ReturnType<typeof setTimeout>> = {};
  private running: Promise<void> | null = null;
  private again = false;

  /** Reads everything again. Calls that come while it's busy share one more read. */
  refresh(): Promise<void> {
    if (this.running) {
      this.again = true;
      return this.running;
    }
    this.running = (async () => {
      do {
        this.again = false;
        await this.read();
        // Many files finishing in a row don't each cost a read.
        if (this.again) await new Promise((r) => setTimeout(r, 200));
      } while (this.again);
      this.running = null;
    })();
    return this.running;
  }

  private async read() {
    // Phones, and computers that don't have a vault yet, go without.
    if (!isWeb) {
      const [items, live] = await Promise.all([api.vaultList().catch(() => this.items), api.liveList().catch(() => this.live)]);
      this.take(items, live);
    }
    await Promise.all(Object.keys(this.lines).map((k) => this.loadLines(k)));
  }

  private take(items: VaultItem[], live: LiveFolder[]) {
    this.items = items;
    this.live = live;
    const fresh = [...items, ...live].filter((i) => i.fresh).map((i) => i.id);
    this.fresh = new Set(this.shown ? [...this.fresh, ...fresh] : fresh);
    const moving = new Set(items.filter((i) => (i.mine ? !i.delivered : i.state === "fetching")).map((i) => i.id));
    for (const id of Object.keys(this.progress)) if (!moving.has(id)) this.stopped(id);
    if (this.shown) this.see();
  }

  /** Everything listed has been seen. */
  private see() {
    const fresh = [...this.items, ...this.live].filter((i) => i.fresh);
    if (fresh.length) api.vaultSeen(Math.max(...fresh.map((i) => i.ts))).catch(() => {});
  }

  opened() {
    this.shown = true;
    this.see();
    this.refresh();
  }

  closed() {
    this.shown = false;
    this.fresh = new Set();
    this.refresh();
  }

  async loadLines(contact: string) {
    try {
      this.lines[contact] = await api.vaultLines(contact);
    } catch {
      this.lines[contact] ??= [];
    }
  }

  moved(id: string, done: number, total: number) {
    this.stopped(id);
    if (done >= total) return;
    this.progress[id] = { done, total };
    // They may have given up, or removed it, without a word.
    this.stale[id] = setTimeout(() => this.stopped(id), QUIET_MS);
  }

  private stopped(id: string) {
    clearTimeout(this.stale[id]);
    delete this.stale[id];
    delete this.progress[id];
  }
}

export const vault = new Vault();

export function vaultLineText(l: VaultLine, name: string): string {
  if (l.folder) return l.mine ? `You shared the folder ${l.folder}, live` : `${name} shared the folder ${l.folder} with you`;
  return `${l.mine ? "You" : name} added ${l.count === 1 ? "a file" : `${l.count} files`} to the vault`;
}
