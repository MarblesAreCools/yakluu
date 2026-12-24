// App-wide state, kept in sync with the backend through `ui-event`.
import { api, errText, PAGE, RETAIN } from "./api";
import { calls } from "./calls.svelte";
import { customEmojis } from "./customEmoji.svelte";
import { isWeb } from "./transport";
import { vault } from "./vault.svelte";
import type { ContactView, DeviceView, Me, MessageView, RemoteState, UiEvent } from "./types";

const TOAST_MS = 4000;

export type Modal = "add" | "settings" | "how" | null;

const byTime = (a: MessageView, b: MessageView) => a.ts - b.ts || (a.id < b.id ? -1 : 1);

class AppState {
  loaded = $state(false);
  startupError = $state<string | null>(null);
  warning = $state<string | null>(null);
  me = $state<Me | null>(null);
  contacts = $state<ContactView[]>([]);
  selected = $state<string | null>(null);
  messages = $state<Record<string, MessageView[]>>({});
  hasOlder = $state<Record<string, boolean>>({});
  /** Every pinned message per chat, most recently pinned first (loaded on opening the chat). */
  pins = $state<Record<string, MessageView[]>>({});
  unread = $state<Record<string, number>>({});
  /** Attachments on their way (by attachment id), in either direction. */
  progress = $state<Record<string, { done: number; total: number }>>({});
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

  get current(): ContactView | undefined {
    return this.contacts.find((c) => c.key === this.selected);
  }

  /** Contacts with the most recent conversation first. */
  get sorted(): ContactView[] {
    const last = (c: ContactView) => this.messages[c.key]?.at(-1)?.ts ?? 0;
    return [...this.contacts].sort((a, b) => last(b) - last(a));
  }

  async init() {
    try {
      const s = await api.getState();
      this.startupError = s.startup_error;
      this.warning = s.warning;
      this.me = s.me;
      this.contacts = s.contacts;
      // Unread counts are kept by the computer, shared with paired phones.
      this.unread = Object.fromEntries(s.contacts.map((c) => [c.key, c.unread]));
      this.firstRun = s.first_run;
      if (s.first_run && !s.startup_error && !isWeb) this.modal = "how";
      if (!s.startup_error) {
        await api.onUiEvent((ev) => this.onEvent(ev));
        // A few contacts at most: load each chat's latest page for previews and order.
        await Promise.all(s.contacts.flatMap((c) => [this.loadHistory(c.key), calls.loadLines(c.key), vault.loadLines(c.key)]));
        vault.refresh();
        await calls.init();
        // Tapping a phone notification opens its chat.
        const linked = isWeb ? new URLSearchParams(location.search).get("chat") : null;
        if (linked && this.contact(linked)) await this.select(linked);
        else if (s.contacts.length === 1) await this.select(s.contacts[0].key);
        if (!isWeb) api.getAutostart().then((on) => (this.autostart = on)).catch(() => {});
      }
    } catch (e) {
      this.startupError = errText(e);
    }
    this.loaded = true;
  }

  /** Loads a chat's newest page once, merging anything that arrived meanwhile.
   *  `fresh` replaces what's loaded (after the phone was offline and missed updates). */
  loadHistory(key: string, fresh = false): Promise<void> {
    this.history[key] ??= api.messages(key).then(
      (page) => {
        const live = fresh ? [] : (this.messages[key] ?? []);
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
    this.me = s.me;
    this.contacts = s.contacts;
    this.unread = Object.fromEntries(s.contacts.map((c) => [c.key, c.unread]));
    this.history = {};
    await Promise.all(s.contacts.map((c) => this.loadHistory(c.key, true)));
    if (this.selected) this.loadPins(this.selected);
    customEmojis.refresh();
    vault.refresh();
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
    for (let i = 0; i < 100; i++) {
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

  /** Adds or replaces a message. New, unpinned messages count toward the 1000 kept. */
  upsert(m: MessageView) {
    this.trackPin(m);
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
    list.push(m);
    list.sort(byTime);
    const c = this.contact(m.contact);
    if (c && !m.pinned) c.kept = Math.min(RETAIN, c.kept + 1);
  }

  remove(contact: string, id: string) {
    const pins = this.pins[contact];
    if (pins) this.pins[contact] = pins.filter((m) => m.id !== id);
    const list = this.messages[contact];
    if (!list) return;
    const gone = list.find((m) => m.id === id);
    if (!gone) return;
    this.messages[contact] = list.filter((m) => m.id !== id);
    const c = this.contact(contact);
    if (c && !gone.pinned) c.kept = Math.max(0, c.kept - 1);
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
      case "connection": {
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
