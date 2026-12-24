// App-wide state, kept in sync with the backend through `ui-event`.
import { api, errText, PAGE, RETAIN } from "./api";
import { calls } from "./calls.svelte";
import { customEmojis } from "./customEmoji.svelte";
import { drafts } from "./drafts";
import { games } from "./games/games.svelte";
import { isWeb } from "./transport";
import { vault } from "./vault.svelte";
import type { DiskView, ChatItem, ContactView, DeviceView, GroupView, InitialState, Me, MessageView, PersonView, RemoteState, UiEvent } from "./types";

const TOAST_MS = 4000;

/** Most people in a group, me included. */
export const MAX_PEOPLE = 10;

export type Modal = "add" | "group" | "settings" | "how" | null;

/** Counts toward the 1000 kept: not pinned, and no files in it (GIFs don't matter). */
const counts = (m: MessageView) => !m.pinned && !(m.attachments ?? []).some((a) => a.mime !== "image/gif");

const byTime = (a: MessageView, b: MessageView) => a.ts - b.ts || (a.id < b.id ? -1 : 1);

class AppState {
  loaded = $state(false);
  startupError = $state<string | null>(null);
  warning = $state<string | null>(null);
  me = $state<Me | null>(null);
  contacts = $state<ContactView[]>([]);
  groups = $state<GroupView[]>([]);
  /** The code Add contact opens with (someone met in a group). */
  addCode = "";
  selected = $state<string | null>(null);
  messages = $state<Record<string, MessageView[]>>({});
  hasOlder = $state<Record<string, boolean>>({});
  /** Every pinned message per chat, most recently pinned first (loaded on opening the chat). */
  pins = $state<Record<string, MessageView[]>>({});
  unread = $state<Record<string, number>>({});
  disk = $state<DiskView>({ waiting: [], bytes: 0, full: [] });
  /** Attachments on their way (by attachment id), in either direction. */
  progress = $state<Record<string, { done: number; total: number }>>({});
  /** Bumped when messages with files come, change or go. */
  filesRev = $state(0);
  /** Bumped when a message arrives in the open chat, so it can offer a "new message" jump. */
  arrivals = $state(0);
  firstRun = $state(false);
  /** The vault page is open (instead of a chat), showing one person's files or everyone's. */
  vault = $state<{ contact: string | null } | null>(null);
  /** Only one dialog is ever open; opening another replaces it. */
  modal = $state<Modal>(null);
  relayDismissed = $state<Record<string, boolean>>({});
  toast = $state<string | null>(null);
  autostart = $state<boolean | null>(null);
  focused = $state(true);
  /** Desktop: paired phones (loaded when Settings opens). */
  devices = $state<DeviceView[] | null>(null);
  /** Phone only: the link to the computer. */
  remote = $state<RemoteState | null>(null);
  /** Phone only: set while notifications can be turned on (needs a tap on iOS). */
  notify = $state<{ enable: () => Promise<void> } | null>(null);
  private history: Record<string, Promise<void> | undefined> = {};
  private toastTimer: ReturnType<typeof setTimeout> | undefined;

  get chats(): ChatItem[] {
    return [
      ...this.contacts.map((contact) => ({ key: contact.key, name: contact.name, contact })),
      ...this.groups.map((group) => ({ key: group.id, name: group.name, group })),
    ];
  }

  get current(): ChatItem | undefined {
    return this.chats.find((c) => c.key === this.selected);
  }

  /** Chats with the most recent conversation first. */
  get sorted(): ChatItem[] {
    const last = (c: ChatItem) => this.messages[c.key]?.at(-1)?.ts ?? 0;
    return this.chats.sort((a, b) => last(b) - last(a));
  }

  /** Someone in a group, as the contact they are now if they're one of mine. */
  person(p: PersonView): { name: string; avatar_b64: string | null } {
    if (p.me) return { name: this.me?.name || "You", avatar_b64: this.me?.avatar_b64 ?? null };
    return this.contact(p.key) ?? p;
  }

  /** Who's behind a key in `group`, also if they left. */
  personIn(group: GroupView, key: string | null | undefined): { name: string; avatar_b64: string | null } {
    const p = [...group.members, ...group.past].find((x) => x.key === key);
    return p ? this.person(p) : { name: "Someone", avatar_b64: null };
  }

  private take(s: InitialState) {
    this.me = s.me;
    this.contacts = s.contacts;
    this.groups = s.groups ?? [];
    // Unread counts are kept by the computer, shared with paired phones.
    this.unread = Object.fromEntries(this.chats.map((c) => [c.key, (c.contact ?? c.group)!.unread]));
  }

  private listening = false;

  async init() {
    try {
      const s = await api.getState();
      this.startupError = s.startup_error;
      this.warning = s.warning;
      this.take(s);
      this.firstRun = s.first_run;
      if (s.first_run && !s.startup_error && !isWeb) this.modal = "how";
      if (!s.startup_error) {
        if (!this.listening) await api.onUiEvent((ev) => this.onEvent(ev));
        this.listening = true;
        // A few contacts at most: load each chat's latest page for previews and order.
        await Promise.all([
          ...this.chats.map((c) => this.loadHistory(c.key)),
          ...s.contacts.flatMap((c) => [calls.loadLines(c.key), vault.loadLines(c.key)]),
        ]);
        vault.refresh();
        if (!isWeb) api.diskStatus().then((d) => (this.disk = d)).catch(() => {});
        await calls.init();
        // Tapping a phone notification opens its chat.
        const linked = isWeb ? new URLSearchParams(location.search).get("chat") : null;
        const all = this.chats;
        if (linked && all.some((c) => c.key === linked)) await this.select(linked);
        else if (all.length === 1) await this.select(all[0].key);
        if (!isWeb) api.getAutostart().then((on) => (this.autostart = on)).catch(() => {});
      }
    } catch (e) {
      this.startupError = errText(e);
    }
    this.loaded = true;
  }

  /** Loads a chat's newest page once, merging anything that arrived meanwhile.
   *  `fresh` replaces what was loaded (after the phone was offline and missed updates). */
  loadHistory(key: string, fresh = false): Promise<void> {
    const old = new Set(fresh ? this.messages[key]?.map((m) => m.id) : []);
    this.history[key] ??= api.messages(key).then(
      (page) => {
        const live = (this.messages[key] ?? []).filter((m) => !old.has(m.id));
        const ids = new Set(page.map((m) => m.id));
        const older = page.length === PAGE;
        // Updates to messages before this page arrive when paging back, fresh.
        const keep = live.filter((m) => !ids.has(m.id) && !(older && m.ts < page[0].ts));
        this.messages[key] = [...page, ...keep].sort(byTime);
        this.hasOlder[key] = older;
      },
      () => {
        this.history[key] = undefined; // Try again next time.
      },
    );
    return this.history[key]!;
  }

  async select(key: string) {
    this.vault = null;
    this.selected = key;
    this.unread[key] = 0;
    // Opening a chat reads it, on the phones too.
    api.markRead(key).catch(() => {});
    this.loadPins(key);
    await this.loadHistory(key);
  }

  /** Desktop: the paired phones, fresh. */
  async loadDevices() {
    this.devices = await api.devices().catch(() => this.devices ?? []);
  }

  /** Phone: back from a chat to the chat list. */
  back() {
    this.selected = null;
  }

  /** Phone: the computer is back after a gap; load everything again. */
  async reload() {
    const s = await api.getState();
    this.take(s);
    this.history = {};
    await Promise.all(this.chats.map((c) => this.loadHistory(c.key, true)));
    if (this.selected) this.loadPins(this.selected);
    customEmojis.refresh();
    vault.refresh();
    games.reload();
    // One that's open stays open, however old its message is.
    for (const [chat, id] of Object.entries(games.open)) this.jumpTo(chat, id).catch(() => {});
  }

  /** Phone: sending waits until the computer is reachable. */
  get sendingPaused() {
    return this.remote !== null && this.remote.state !== "online";
  }

  loadPins(key: string) {
    api.pinned(key).then(
      (list) => (this.pins[key] = list),
      () => {},
    );
  }

  /** Keeps the pin list in step with a changed message. */
  private trackPin(m: MessageView) {
    const list = this.pins[m.contact];
    if (!list) return;
    const i = list.findIndex((x) => x.id === m.id);
    if (m.pinned) {
      if (i >= 0) list[i] = m;
      else list.unshift(m);
    } else if (i >= 0) {
      list.splice(i, 1);
    }
  }

  /** Pages back through history until message `id` is loaded. False if it isn't there. */
  async jumpTo(key: string, id: string): Promise<boolean> {
    for (let i = 0; i < 1000; i++) {
      if (this.messages[key]?.some((m) => m.id === id)) return true;
      if (!this.hasOlder[key]) return false;
      await this.loadOlder(key);
    }
    return false;
  }

  async loadOlder(key: string) {
    const list = this.messages[key];
    if (!list?.length) return;
    const page = await api.messages(key, list[0].id);
    // Merge into the list as it is now: messages may have changed or gone meanwhile.
    const now = this.messages[key] ?? [];
    const ids = new Set(now.map((m) => m.id));
    this.messages[key] = [...page.filter((m) => !ids.has(m.id)), ...now].sort(byTime);
    this.hasOlder[key] = page.length === PAGE;
  }

  contact(key: string) {
    return this.contacts.find((c) => c.key === key);
  }

  /** What counts the messages kept in a chat. */
  private counted(key: string): { kept: number } | undefined {
    return this.contact(key) ?? this.groups.find((g) => g.id === key);
  }

  /** Adds or replaces a group. */
  putGroup(g: GroupView) {
    const i = this.groups.findIndex((x) => x.id === g.id);
    if (i >= 0) {
      this.groups[i] = { ...g, kept: this.groups[i].kept };
      return;
    }
    this.groups.push(g);
    this.loadHistory(g.id);
  }

  private dropGroup(id: string) {
    this.groups = this.groups.filter((g) => g.id !== id);
    if (this.selected === id) this.selected = null;
    for (const by of [this.messages, this.unread, this.pins, this.hasOlder, this.history]) delete by[id];
    drafts.delete(id);
  }

  /** Adds or replaces a message. New, unpinned messages count toward the 1000 kept. */
  upsert(m: MessageView) {
    this.trackPin(m);
    if (m.attachments?.length) this.filesRev++;
    for (const a of m.attachments ?? []) if (a.state !== "fetching") delete this.progress[a.id];
    const list = (this.messages[m.contact] ??= []);
    const i = list.findIndex((x) => x.id === m.id);
    if (i >= 0) {
      list[i] = m;
      return;
    }
    // An update to a message older than what's loaded: it'll come fresh when paging back.
    // Ignoring it keeps the paging cursor (the oldest loaded message) intact.
    if (this.hasOlder[m.contact] && list.length && m.ts < list[0].ts) return;
    // Nearly always the newest, so look for its place from the end.
    let at = list.length;
    while (at > 0 && byTime(list[at - 1], m) > 0) at--;
    list.splice(at, 0, m);
    const c = this.counted(m.contact);
    if (c && counts(m)) c.kept = Math.min(RETAIN, c.kept + 1);
  }

  remove(contact: string, id: string) {
    const pins = this.pins[contact];
    if (pins) this.pins[contact] = pins.filter((m) => m.id !== id);
    const list = this.messages[contact];
    if (!list) return;
    const gone = list.find((m) => m.id === id);
    if (!gone) return;
    if (gone.attachments?.length) this.filesRev++;
    this.messages[contact] = list.filter((m) => m.id !== id);
    const c = this.counted(contact);
    if (c && counts(gone)) c.kept = Math.max(0, c.kept - 1);
  }

  onEvent(ev: UiEvent) {
    if (calls.onEvent(ev, (key) => this.contact(key)?.name ?? "They")) return;
    switch (ev.type) {
      case "message":
        this.upsert(ev.message);
        break;
      case "arrived":
        if (ev.contact === this.selected) this.arrivals++;
        break;
      case "unread":
        this.unread[ev.contact] = ev.count;
        break;
      case "progress":
        if (ev.done >= ev.total) delete this.progress[ev.att];
        else this.progress[ev.att] = { done: ev.done, total: ev.total };
        break;
      case "emojis":
        if (ev.picture) customEmojis.arrived(ev.picture);
        else customEmojis.refresh();
        break;
      case "disk":
        this.disk = ev.disk;
        break;
      case "move":
        games.moved(ev.game, ev.move);
        break;
      case "play":
        games.heard(ev.game, ev.from, ev.data);
        break;
      case "vault":
        vault.refresh();
        break;
      case "vault_progress":
        vault.moved(ev.id, ev.done, ev.total);
        break;
      case "devices":
        if (this.devices !== null) this.loadDevices();
        break;
      case "message_removed":
        this.remove(ev.contact, ev.id);
        break;
      case "contact": {
        const i = this.contacts.findIndex((c) => c.key === ev.contact.key);
        if (i >= 0) this.contacts[i] = { ...ev.contact, kept: this.contacts[i].kept };
        else this.contacts.push(ev.contact);
        break;
      }
      case "group":
        this.putGroup(ev.group);
        break;
      case "group_gone":
        this.dropGroup(ev.id);
        break;
      case "connection": {
        for (const g of this.groups) for (const p of g.members) if (p.key === ev.contact) p.state = ev.state;
        const c = this.contact(ev.contact);
        if (!c) break;
        const was = c.state;
        c.state = ev.state;
        if (was === "relay" && ev.state === "direct") {
          this.relayDismissed[c.key] = false;
          this.showToast("Direct connection restored");
        }
        break;
      }
    }
  }

  /** Unread messages across every chat, for the app icon's badge. */
  get unreadTotal() {
    return Object.values(this.unread).reduce((a, b) => a + b, 0);
  }

  setFocused(on: boolean) {
    this.focused = on;
    if (on && this.selected && !this.vault) this.unread[this.selected] = 0;
  }

  showToast(text: string) {
    this.toast = text;
    clearTimeout(this.toastTimer);
    this.toastTimer = setTimeout(() => (this.toast = null), TOAST_MS);
  }

  async send(contact: string, body: string, replyTo: string | null, attachments: string[] = [], preview: string | null = null) {
    const m = await api.send(contact, body, replyTo, attachments, preview);
    this.upsert(m);
  }

  async closeModal() {
    const was = this.modal;
    this.modal = null;
    if (was === "how" && this.firstRun) {
      this.firstRun = false;
      await api.dismissFirstRun().catch(() => {});
    }
  }

  addContact(c: ContactView) {
    if (!this.contact(c.key)) this.contacts.push(c);
    this.messages[c.key] ??= [];
    calls.lines[c.key] ??= [];
    vault.lines[c.key] ??= [];
    this.history[c.key] ??= Promise.resolve();
  }

  async setAutostart(on: boolean) {
    this.autostart = await api.setAutostart(on);
  }
}

export const app = new AppState();
