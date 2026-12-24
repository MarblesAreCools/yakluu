<script lang="ts">
  import Icon from "./Icon.svelte";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { fly, slide } from "svelte/transition";
  import { api, errText, RETAIN } from "../api";
  import { app } from "../app.svelte";
  import { callLineText, calls } from "../calls.svelte";
  import { customEmojis } from "../customEmoji.svelte";
  import { drafts, giveBack, open, together, type Aside, type Draft } from "../drafts";
  import { run, suggestions, type Command } from "../games/commands";
  import { games } from "../games/games.svelte";
  import type { Options } from "../games/engine";
  import { d, motion } from "../motion.svelte";
  import { addPoster, mediaPreview, saveFile, MAX_FILE, MAX_FILES, present, stagedUrl, tooBig, tooMany, upload } from "../media";
  import { isWeb } from "../transport";
  import { vault, vaultLineText } from "../vault.svelte";
  import { pieces } from "../links";
  import type { AttachmentView, CallLineView, ContactView, GroupView, LinkPreviewView, MessageView, Staged, VaultLine } from "../types";
  import AttachChips, { type Chip } from "./AttachChips.svelte";
  import Avatar from "./Avatar.svelte";
  import Badge from "./Badge.svelte";
  import CallBar from "./CallBar.svelte";
  import ConfirmDelete from "./ConfirmDelete.svelte";
  import EmojiText from "./EmojiText.svelte";
  import GroupPanel from "./GroupPanel.svelte";
  import FilesPanel from "./FilesPanel.svelte";
  import GameView from "./GameView.svelte";
  import GamesPicker from "./GamesPicker.svelte";
  import GameIcon from "./GameIcon.svelte";
  import GifPicker from "./GifPicker.svelte";
  import LinkCard from "./LinkCard.svelte";
  import Message from "./Message.svelte";
  import Modal from "./Modal.svelte";
  import MessageMenu from "./MessageMenu.svelte";
  import PinsPanel from "./PinsPanel.svelte";
  import Viewer, { type Photo } from "./Viewer.svelte";
  import VideoStage from "./VideoStage.svelte";

  /** A chat with a contact, or a group. */
  let { contact, group }: { contact?: ContactView; group?: GroupView } = $props();
  // Each chat gets its own component, so this never changes (and outlives the chat's deletion).
  const chat = untrack(() => group?.id ?? contact!.key);
  const title = $derived(group?.name ?? contact?.name ?? "");
  /** A group I left or was taken out of: only its history is left. */
  const over = $derived(!!group && !group.active);
  let groupOpen = $state(false);
  /** Who wrote a message that isn't mine. */
  const who = (m: MessageView) => (group ? app.personIn(group, m.from) : contact!);
  const nameOf = (key: string) => (group ? app.personIn(group, key).name : title);
  const online = $derived((group?.members ?? []).filter((p) => !p.me && (p.state === "direct" || p.state === "relay")).length);
  /** A pause that ends a run of messages. */
  const PAUSE = 5 * 60_000;
  /** Whether row `i` goes on where the one before left off: same person, shortly after. */
  function joined(i: number): boolean {
    const [a, b] = [rows[i - 1]?.m, rows[i]?.m];
    return !!a && !!b && a.from_me === b.from_me && a.from === b.from && b.ts - a.ts < PAUSE && dayLabel(a.ts) === dayLabel(b.ts);
  }
  /** Over the first message of a run by one person. The top row always says who, so it
      doesn't change size when older ones are drawn above it. */
  function author(i: number, top: boolean): string | null {
    const m = rows[i].m;
    return group && m && !m.from_me && (top || !joined(i)) ? who(m).name : null;
  }

  async function deleteGroup() {
    try {
      await api.groupHide(chat);
    } catch (e) {
      error = errText(e);
      hiding = false;
    }
  }
  let hiding = $state(false);

  const RELAY_COPY =
    "Connected through backup relay: slower connection, calls limited to 720p. Messages are still end-to-end encrypted.";
  const CONN: Record<string, string> = {
    direct: "● Direct connection",
    relay: "● Backup relay",
    connecting: "Connecting…",
    offline: "Offline · messages wait until they're online",
  };
  const MAX_BODY = 4000;

  /** What was left here last time. */
  // svelte-ignore state_referenced_locally
  const left = drafts.get(chat);
  // svelte-ignore state_referenced_locally
  drafts.delete(chat);
  const still = (m: MessageView | null | undefined) => (m && app.messages[chat]?.find((x) => x.id === m.id)) ?? null;

  let text = $state(left?.text ?? "");
  let error = $state<string | null>(null);
  let replyTo = $state<MessageView | null>(still(left?.replyTo));
  let editing = $state<MessageView | null>(still(left?.editing));
  /** What was being written when an edit began. */
  let aside: Aside | null = left?.aside ?? null;
  let list: HTMLDivElement | undefined = $state();
  let box: HTMLTextAreaElement | undefined = $state();
  let pill = $state(false);
  let menu = $state<{ id: string; x: number; y: number; att?: string } | null>(null);
  /** Files waiting to go with the next message. */
  let chips = $state<Chip[]>(left?.chips ?? []);
  const adding = $derived(chips.some((c) => c.uploading !== undefined));
  let fileInput: HTMLInputElement | undefined = $state();
  /** The photo viewer, open at one photo of this chat. */
  let viewing = $state<number | null>(null);
  /** The emoji picker: for the message box, or (with `react`) to react to that message. */
  let picker = $state<{ x: number; y: number; react: string | null } | null>(null);
  let EmojiPicker = $state<typeof import("./EmojiPicker.svelte").default | null>(null);

  $effect(() => {
    const key = chat;
    untrack(() => customEmojis.load(key));
  });

  /** Loads the picker on first use; false (with a message) if it can't. */
  async function pickerReady(): Promise<boolean> {
    if (EmojiPicker) return true;
    try {
      EmojiPicker = (await import("./EmojiPicker.svelte")).default;
      return true;
    } catch {
      error = "Couldn't open the emoji picker. Reload and try again.";
      return false;
    }
  }

  /** Opens the picker (or closes it, if it's open for the same thing). */
  async function showPicker(x: number, y: number, react: string | null) {
    if (picker && picker.react === react) {
      closePicker();
      return;
    }
    if (await pickerReady()) {
      gifs = null;
      picker = { x, y, react };
    }
  }
  /** The GIF picker (desktop), with its corner at (x, y). */
  let gifs = $state<{ x: number; y: number } | null>(null);

  function openGifs(e: MouseEvent) {
    if (gifs) {
      gifs = null;
      return;
    }
    picker = null;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    gifs = { x: r.left, y: r.top - 6 };
  }

  /** Sends a GIF the picker staged, as its own message (replying, if a reply is set up). */
  async function sendGif(s: Staged) {
    const reply = editing ? null : replyTo;
    try {
      await app.send(chat, "", reply?.id ?? null, [s.id]);
    } catch (e) {
      api.discardStaged(s.id).catch(() => {});
      throw e;
    }
    if (reply && replyTo === reply) replyTo = null;
  }

  async function favorite(m: MessageView, a: AttachmentView) {
    error = null;
    try {
      await api.gifFavoriteAtt(m.id, a.id);
      app.showToast("Added to favorite GIFs");
    } catch (e) {
      error = errText(e);
    }
  }

  // The link preview for what's being typed (desktop): fetched by this computer
  // a moment after a link appears, and sent with the message if still there.
  const LINK_WAIT_MS = 600;
  let card = $state<LinkPreviewView | null>(null);
  /** A link whose preview was removed with ✕: not offered again for this message. */
  let cardOff = $state<string | null>(null);
  const firstLink = $derived(isWeb || editing ? null : (pieces(text).find((p) => p.url)?.url ?? null));
  let cardSeq = 0;
  $effect(() => {
    const url = firstLink;
    const n = ++cardSeq;
    const shown = untrack(() => card);
    if (shown && shown.url !== url) card = null;
    if (!url || url === untrack(() => cardOff) || shown?.url === url) return;
    const t = setTimeout(async () => {
      try {
        const p = await api.linkPreview(url);
        if (n === cardSeq && firstLink === url && url !== cardOff) card = p;
      } catch {
        // No preview; the message goes without one.
      }
    }, LINK_WAIT_MS);
    return () => clearTimeout(t);
  });

  let confirming = $state<MessageView | null>(null);
  let loadingOlder = false;
  let atBottom = true;

  const msgs = $derived(app.messages[chat] ?? []);
  // Call and vault lines sit among the messages by time. With older messages not loaded yet,
  // only lines from the loaded stretch show, so they don't pile up at the top.
  type Row = { ts: number; key: string; m?: MessageView; line?: CallLineView; added?: VaultLine };
  const rows = $derived.by<Row[]>(() => {
    const from = app.hasOlder[chat] && msgs.length ? msgs[0].ts : -Infinity;
    const lines = (calls.lines[chat] ?? []).filter((l) => l.ts >= from);
    const added = (vault.lines[chat] ?? []).filter((l) => l.ts >= from);
    const out: Row[] = msgs.map((m) => ({ m, ts: m.ts, key: m.id }));
    for (const line of lines) out.push({ line, ts: line.ts, key: `call-${line.id}` });
    for (const l of added) out.push({ added: l, ts: l.ts, key: `vault-${l.id}` });
    return lines.length || added.length ? out.sort((a, b) => a.ts - b.ts) : out;
  });
  /** Rows drawn at once; more as you scroll up. A full chat has a thousand messages. */
  const CHUNK = 60;
  /** The time of the first row drawn, or null for the newest `CHUNK`. */
  let topTs = $state<number | null>(null);
  const from = $derived.by(() => {
    const newest = Math.max(0, rows.length - CHUNK);
    if (topTs === null) return newest;
    const i = rows.findIndex((r) => r.ts >= topTs!);
    return i < 0 ? newest : i;
  });
  const drawn = $derived(rows.slice(from));
  /** Rows are coming into or going out of view, not arriving or being deleted: no animation. */
  let quiet = true;
  const animate = () => !quiet;
  async function show(ts: number | null) {
    quiet = true;
    topTs = ts;
    await tick();
    quiet = false;
  }
  const lineTime = (ts: number) => new Date(ts).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  const call = $derived(calls.with(chat));
  const ended = $derived(calls.ended?.contact === chat ? calls.ended.text : null);
  const cantCall = $derived(contact ? calls.cantCall(contact) : null);

  async function startCall() {
    error = null;
    try {
      await calls.start(chat);
    } catch (e) {
      error = errText(e);
    }
  }
  // Every pin in this chat, however old, most recently pinned first.
  const pinned = $derived(app.pins[chat] ?? []);
  let pinsOpen = $state(false);
  let filesOpen = $state(false);
  let filesBtn: HTMLButtonElement | undefined = $state();
  let pinBtn: HTMLButtonElement | undefined = $state();
  let pinBar: HTMLButtonElement | undefined = $state();
  let flash = $state<string | null>(null);
  let flashTimer: ReturnType<typeof setTimeout> | undefined;

  async function jump(id: string) {
    pinsOpen = filesOpen = false;
    if (!(await app.jumpTo(chat, id))) {
      error = "Couldn't find that message in this chat's history.";
      return;
    }
    const at = rows.findIndex((r) => r.key === id);
    if (at >= 0 && at < from) await show(rows[Math.max(0, at - 10)].ts);
    await tick();
    list?.querySelector(`[data-id="${id}"]`)?.scrollIntoView({ block: "center" });
    flash = id;
    clearTimeout(flashTimer);
    flashTimer = setTimeout(() => (flash = null), 1600);
  }
  const byId = $derived(new Map(msgs.map((m) => [m.id, m])));
  // The menu always shows the message as it is now, and closes if it's gone.
  const menuMsg = $derived(menu ? byId.get(menu.id) ?? null : null);
  const confirmMsg = $derived(confirming ? byId.get(confirming.id) ?? null : null);
  // If the message goes away (deleted by them, or trimmed), forget the menu or confirm too.
  $effect(() => {
    if (menu && !menuMsg) menu = null;
    if (confirming && !confirmMsg) confirming = null;
  });
  // Every photo here, oldest first, for stepping through in the viewer.
  const photos = $derived<Photo[]>(
    msgs.flatMap((m) => (m.attachments ?? []).filter((a) => a.kind === "image" && present(a)).map((att) => ({ msg: m.id, att }))),
  );
  const menuAtt = $derived(menu?.att ? (menuMsg?.attachments ?? []).find((a) => a.id === menu!.att) ?? null : null);

  function openPhoto(msg: string, att: string) {
    const i = photos.findIndex((p) => p.msg === msg && p.att.id === att);
    if (i >= 0) viewing = i;
  }

  async function save(msg: string, att: AttachmentView) {
    error = null;
    try {
      await saveFile(msg, att);
    } catch (e) {
      error = errText(e);
    }
  }

  /** Refused before anything is copied: too many files at once. */
  function roomFor(n: number): boolean {
    if (chips.length + n > MAX_FILES) {
      error = tooMany;
      return false;
    }
    return true;
  }

  /** Desktop: files on this computer (the 📎 picker, or dropped on the window). */
  async function addPaths(paths: string[]) {
    if (!paths.length || !roomFor(paths.length)) return;
    error = null;
    try {
      const staged = await api.attachPaths(paths);
      if (closed) {
        for (const s of staged) api.discardStaged(s.id).catch(() => {});
        return;
      }
      for (const s of staged) {
        chips.push({ ...s, preview: s.kind === "image" ? stagedUrl(s.id) : undefined });
        addPoster(s, stagedUrl(s.id));
      }
    } catch (e) {
      error = errText(e);
    }
  }

  /** Files from the page itself (pasted, or picked on a phone), sent to the computer in pieces. */
  async function addFiles(files: File[]) {
    if (!files.length || !roomFor(files.length)) return;
    const big = files.find((f) => f.size > MAX_FILE);
    if (big) {
      error = tooBig(big.name);
      return;
    }
    error = null;
    await Promise.all(
      files.map(async (f, i) => {
        const tmp: Chip = { id: `adding-${Date.now()}-${i}`, name: f.name || "file", mime: f.type, size: f.size, kind: "file", uploading: 0 };
        chips.push(tmp);
        const at = () => chips.findIndex((c) => c.id === tmp.id);
        try {
          const s = await upload(f, (done) => {
            const k = at();
            if (k >= 0) chips[k].uploading = Math.floor((done * 100) / Math.max(1, f.size));
          });
          const local = URL.createObjectURL(f);
          const k = closed ? -1 : at();
          if (k < 0) {
            // Removed while adding (the chat closed): don't keep it on the computer.
            api.discardStaged(s.id).catch(() => {});
            URL.revokeObjectURL(local);
            return;
          }
          chips[k] = { ...s, preview: s.kind === "image" ? local : undefined };
          // Its picture is made from this, so it's let go after.
          if (s.kind !== "image") addPoster(s, local).finally(() => URL.revokeObjectURL(local));
        } catch (e) {
          error = errText(e);
          const k = at();
          if (k >= 0) chips.splice(k, 1);
        }
      }),
    );
  }

  function removeChip(c: Chip) {
    chips = chips.filter((x) => x.id !== c.id);
    if (c.preview?.startsWith("blob:")) URL.revokeObjectURL(c.preview);
    api.discardStaged(c.id).catch(() => {});
  }

  async function pickFiles() {
    if (isWeb) {
      fileInput?.click();
      return;
    }
    error = null;
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const picked = await open({ multiple: true, directory: false, title: "Attach files" });
      if (picked) await addPaths(Array.isArray(picked) ? picked : [picked]);
    } catch (e) {
      error = errText(e);
    }
  }

  function paste(e: ClipboardEvent) {
    const files = [...(e.clipboardData?.files ?? [])];
    if (!files.length) return;
    e.preventDefault();
    addFiles(files);
  }

  // Desktop: files dropped on the window come with their paths.
  let unlistenDrop: (() => void) | undefined;
  onMount(() => {
    if (isWeb) return;
    let gone = false;
    import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((e) => {
          if (e.payload.type === "drop") addPaths(e.payload.paths);
        }),
      )
      .then((un) => (gone ? un() : (unlistenDrop = un)))
      .catch(() => {});
    return () => {
      gone = true;
      unlistenDrop?.();
    };
  });

  // What's in the composer is kept until the chat is opened again.
  // Uploads still on their way are dropped as they finish.
  let closed = false;
  /** Files in the message being sent right now. */
  const going = new Set<string>();
  const draft = (): Draft => ({ text, chips: [...chips], replyTo, editing, aside });
  function takeBack(back: Draft) {
    ({ text, chips, replyTo, editing, aside } = together(back, draft()));
  }
  open.set(chat, takeBack);
  onDestroy(() => {
    closed = true;
    if (open.get(chat) === takeBack) open.delete(chat);
    const ready = chips.filter((c) => c.uploading === undefined && !going.has(c.id));
    if (text || ready.length || replyTo || aside) drafts.set(chat, { ...draft(), chips: ready });
  });

  const showRelay = $derived(contact?.state === "relay" && !app.relayDismissed[chat]);
  const length = $derived([...text].length);

  // Changes at midnight, so "Today" and "Yesterday" stay right if the app stays open.
  let today = $state(new Date().toDateString());
  $effect(() => {
    const tomorrow = new Date();
    tomorrow.setHours(24, 0, 1, 0);
    const t = setTimeout(() => (today = new Date().toDateString()), tomorrow.getTime() - Date.now());
    return () => clearTimeout(t);
  });

  function dayLabel(ts: number) {
    const day = new Date(ts).toDateString();
    const now = new Date(today);
    if (day === now.toDateString()) return "Today";
    if (day === new Date(now.getTime() - 864e5).toDateString()) return "Yesterday";
    return new Date(ts).toLocaleDateString([], { weekday: "long", month: "short", day: "numeric" });
  }

  const nearBottom = () => !list || list.scrollHeight - list.scrollTop - list.clientHeight < 80;

  function toBottom(smooth: boolean) {
    list?.scrollTo({ top: list.scrollHeight, behavior: smooth && !motion.reduced ? "smooth" : "auto" });
    pill = false;
  }

  // When the newest message changes: follow it if we're at the bottom (or sent it),
  // otherwise offer a jump button instead of yanking the view.
  let newest = "";
  let newestTs = 0;
  let first = true;
  // Measure where the view is just before the DOM changes, so a scroll event
  // that hasn't fired yet can't leave us following (or not) by mistake.
  $effect.pre(() => {
    msgs.length;
    untrack(() => {
      if (list) atBottom = nearBottom();
      hold();
    });
  });
  $effect(() => {
    const last = msgs.at(-1);
    const id = last?.id ?? "";
    untrack(() => {
      if (id === newest) return;
      // The newest one went away: what's last now isn't new.
      const gone = !!last && last.ts < newestTs;
      newest = id;
      newestTs = last?.ts ?? 0;
      if (!last || gone) return;
      if (first || atBottom || last.from_me) {
        const smooth = !first;
        first = false;
        // Following along: older rows scrolled past are let go.
        (topTs === null ? tick() : show(null)).then(() => {
          quiet = false;
          toBottom(smooth);
        });
      } else {
        pill = true;
      }
    });
  });

  /** Reading further up: what's drawn stays put when messages arrive. */
  function hold() {
    if (!atBottom && topTs === null && rows.length) topTs = rows[from].ts;
  }

  async function onscroll() {
    atBottom = nearBottom();
    if (atBottom) pill = false;
    hold();
    // Near the top: quietly draw (and load) older messages and keep the view where it was.
    if (list && list.scrollTop < 400 && (from > 0 || app.hasOlder[chat]) && !loadingOlder) {
      loadingOlder = true;
      // Some browsers keep the view in place themselves; together that would be twice.
      list.style.overflowAnchor = "none";
      try {
        if (from === 0) {
          topTs = rows[0]?.ts ?? null;
          await app.loadOlder(chat);
          await tick();
        }
        const before = list.scrollHeight;
        await show(rows[Math.max(0, from - CHUNK)]?.ts ?? null);
        list.scrollTop += list.scrollHeight - before;
      } catch (e) {
        error = errText(e);
      } finally {
        loadingOlder = false;
        requestAnimationFrame(() => list?.style.removeProperty("overflow-anchor"));
      }
    }
  }

  onMount(() => {
    if (!app.modal) box?.focus();
  });

  let sending = false;
  async function submit() {
    const body = text.trim();
    const files = editing ? [] : chips.filter((c) => c.uploading === undefined);
    if ((!body && !files.length) || (files.length && adding) || sending || app.sendingPaused) return;
    if (!editing && !files.length && (await command(body))) return;
    sending = true;
    error = null;
    const target = editing;
    const back: Draft = { text, chips: files, replyTo, editing, aside: null };
    const preview = !target && card && body.includes(card.url) ? card.url : null;
    // Clear now, so a second Enter can't resend and typing during the send is kept.
    for (const c of files) going.add(c.id);
    text = "";
    card = null;
    cardOff = null;
    if (target) editDone();
    else replyTo = null;
    try {
      if (target) app.upsert(await api.edit(target.id, body));
      else {
        await app.send(chat, body, back.replyTo?.id ?? null, files.map((c) => c.id), preview);
        const sent = new Set(files.map((c) => c.id));
        for (const c of files) if (c.preview?.startsWith("blob:")) URL.revokeObjectURL(c.preview);
        chips = chips.filter((c) => !sent.has(c.id));
      }
    } catch (e) {
      error = errText(e);
      giveBack(chat, back);
    } finally {
      going.clear();
      sending = false;
    }
  }

  // Games.
  const game = $derived(byId.get(games.open[chat] ?? "") ?? null);
  const turns = $derived(over ? 0 : games.waiting(chat).length);
  const openGames = (id?: string, opt?: Options) => (games.picking = { chat, game: id, opt });
  const commands = $derived(editing || over ? [] : suggestions(text));
  let at = $state(0);
  $effect(() => {
    commands;
    at = 0;
  });

  /** Does what's after the slash. False if it's just a message. */
  async function command(said: string): Promise<boolean> {
    const a = run(said);
    if (!a) return false;
    error = null;
    if ("error" in a) error = a.error;
    else {
      const draft = text;
      text = "";
      try {
        if ("open" in a) openGames();
        else if ("say" in a) await app.send(chat, a.say, replyTo?.id ?? null);
        else openGames(a.game.id, a.opt);
        if ("say" in a) replyTo = null;
      } catch (e) {
        error = errText(e);
        text ||= draft;
      }
    }
    return true;
  }

  function complete(c: Command) {
    const alone = c.game || ["games", "flip", "shrug", "tableflip"].includes(c.name);
    if (alone) command(`/${c.name}`);
    else text = `/${c.name} `;
    box?.focus();
  }

  /** What they say while I'm in a game, for a moment. */
  let latest = $state<{ name: string; text: string; game: string | null } | null>(null);
  $effect(() => {
    if (!app.arrivals || !untrack(() => game)) return;
    const m = untrack(() => msgs.findLast((x) => !x.from_me));
    if (!m) return;
    latest = { name: untrack(() => who(m).name), text: untrack(() => label(m)), game: m.game ? m.id : null };
    const t = setTimeout(() => (latest = null), 6000);
    return () => clearTimeout(t);
  });

  /** Like Discord: start typing anywhere and it goes into the message box. */
  function typeAnywhere(e: KeyboardEvent) {
    if (app.modal || games.picking || game || over || groupOpen || menu || picker || gifs || confirming || pinsOpen || filesOpen || viewing !== null || e.ctrlKey || e.metaKey || e.altKey || e.key.length !== 1 || e.isComposing) return;
    // Space presses whatever button has focus; it never starts a message.
    if (e.key === " ") return;
    const t = e.target as HTMLElement | null;
    if (t?.closest("input, textarea, select, [contenteditable]")) return;
    // Focus moves before the browser inserts the character, so it lands in the box.
    box?.focus();
  }

  function keydown(e: KeyboardEvent) {
    if (commands.length && !e.isComposing) {
      const step = e.key === "ArrowDown" ? 1 : e.key === "ArrowUp" ? -1 : 0;
      if (step || e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
        e.preventDefault();
        if (step) at = (at + step + commands.length) % commands.length;
        else complete(commands[at]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        text = "";
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing && e.keyCode !== 229) {
      e.preventDefault();
      submit();
    } else if (e.key === "Escape" && (replyTo || editing)) {
      e.stopPropagation();
      cancelContext();
    } else if (e.key === "ArrowUp" && !text) {
      // Like most chat apps: ↑ in an empty box edits your last message.
      const mine = msgs.findLast((m) => m.from_me && !m.game);
      if (mine) {
        e.preventDefault();
        startEdit(mine);
      }
    }
  }

  function openPicker(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    showPicker(r.left, r.top - 6, null);
  }

  /** Puts `e` where the cursor is in the message box, and the cursor after it. */
  async function insertEmoji(e: string) {
    if (!box) return;
    const start = box.selectionStart ?? text.length;
    const end = box.selectionEnd ?? start;
    if (text.length - (end - start) + e.length > MAX_BODY) return;
    text = text.slice(0, start) + e + text.slice(end);
    await tick();
    box.setSelectionRange(start + e.length, start + e.length);
  }

  function closePicker() {
    const forBox = picker && !picker.react;
    picker = null;
    if (forBox && !matchMedia("(pointer: coarse)").matches) box?.focus();
  }

  function cancelContext() {
    if (editing) editDone();
    else replyTo = null;
  }

  /** Back to what was being written before the edit. */
  function editDone() {
    text = aside?.text ?? "";
    replyTo = aside?.replyTo ?? null;
    editing = aside = null;
  }

  async function act(fn: () => Promise<MessageView | null>) {
    error = null;
    try {
      const m = await fn();
      if (m) app.upsert(m);
    } catch (e) {
      error = errText(e);
    }
  }

  function startEdit(m: MessageView) {
    if (!editing) aside = { text, replyTo };
    editing = m;
    replyTo = null;
    text = m.body;
    tick().then(() => {
      box?.focus();
      box?.setSelectionRange(text.length, text.length);
    });
  }

  function reply(m: MessageView) {
    if (editing) editDone();
    replyTo = m;
    box?.focus();
  }

  async function copy(m: MessageView) {
    try {
      await navigator.clipboard.writeText(m.body);
      app.showToast("Copied");
    } catch {
      error = "Couldn't copy. Select the text and copy it yourself.";
    }
  }

  async function remove(m: MessageView) {
    await act(async () => {
      await api.delete(m.id);
      app.remove(m.contact, m.id);
      return null;
    });
  }

  const snippet = (id: string | null) =>
    id === null ? null : (byId.has(id) ? label(byId.get(id)!).split("\n")[0] : "Message no longer kept");
  /** A message's text, or what it carries if it has no caption. */
  const label = (m: MessageView) => m.body || mediaPreview(m) || "";
</script>

<svelte:window onkeydown={typeAnywhere} />

{#if menu && menuMsg}
  {@const m = menuMsg}
  {#key menu}
  <MessageMenu {m} readonly={over} x={menu.x} y={menu.y} att={menuAtt} onsave={(a) => save(m.id, a)} onclose={() => (menu = null)}
    onfavorite={isWeb ? undefined : (a) => favorite(m, a)}
    onreply={() => reply(m)} onedit={() => startEdit(m)} onpin={() => act(() => api.pin(m.id, !m.pinned))}
    oncopy={() => copy(m)} ondelete={() => (confirming = m)}
    onreact={(emoji, on) => act(() => api.react(m.id, emoji, on))}
    onmore={(x, y) => showPicker(x, y, m.id)} />
  {/key}
{/if}
{#if picker && EmojiPicker}
  {@const target = picker.react}
  <!-- A fresh picker for each opening (it places itself once). -->
  {#key picker}
    <EmojiPicker x={picker.x} y={picker.y} forReaction={!!target} onclose={closePicker}
      custom={customEmojis.lists[chat] ?? []} theirName={title}
      onadd={isWeb ? undefined : () => {
        picker = null;
        app.modal = "settings";
      }}
      onpick={(e) => (target ? act(() => api.react(target, e, true)) : insertEmoji(e))} />
  {/key}
{/if}
{#if gifs}
  {#key gifs}
    <GifPicker x={gifs.x} y={gifs.y} onsend={sendGif} onclose={() => (gifs = null)} />
  {/key}
{/if}
{#if viewing !== null && photos.length}
  <Viewer {photos} start={viewing} onclose={() => (viewing = null)} onsave={(p) => save(p.msg, p.att)} />
{/if}
{#if confirming && confirmMsg}
  {@const m = confirmMsg}
  <ConfirmDelete body={label(m)} group={!!group} oncancel={() => (confirming = null)}
    onconfirm={() => { remove(m); confirming = null; }} />
{/if}

{#if games.picking?.chat === chat}
  <GamesPicker {contact} {group} game={games.picking.game} opt={games.picking.opt} onclose={() => (games.picking = null)} />
{/if}
{#if group && groupOpen}<GroupPanel {group} onclose={() => (groupOpen = false)} />{/if}
{#if hiding}
  <Modal title="Delete this chat?" onclose={() => (hiding = false)} width={420}>
    <p>“{title}” and its messages go from this computer. The others keep theirs. This can't be undone.</p>
    <div class="askrow">
      <button class="btn ghost" onclick={() => (hiding = false)}>Cancel</button>
      <button class="btn danger" onclick={deleteGroup}>Delete</button>
    </div>
  </Modal>
{/if}

<section class="main">
  <header class="head">
    <button class="back" aria-label="Back to chats" title="Back to chats" onclick={() => app.back()}><Icon name="back" size={24} /></button>
    <Avatar name={title} src={contact?.avatar_b64 ?? null} presence={contact?.state ?? null} group={!!group} />
    <div class="who">
      <div class="n" title={title}>{title}</div>
      <div class="sub">
        <span class="lock" title="Only you and the people here can read it"><Icon name="lock" size={12} /></span> end-to-end encrypted ·
        {#if contact}<span class="conn {contact.state}">{CONN[contact.state]}</span>
        {:else if over}you're not in it any more
        {:else if group}{group.members.length} people{#if online}{" · "}{online} {online === 1 ? "other" : "others"} online{/if}{/if}
      </div>
    </div>
    <button class="pinbtn" class:on={pinsOpen} bind:this={pinBtn} aria-label="Pinned messages" title="Pinned messages"
      aria-expanded={pinsOpen} onclick={() => (pinsOpen = !pinsOpen)}>
      <Icon name="pin" />{#if pinned.length}<span class="count">{pinned.length}</span>{/if}
    </button>
    <button class="callbtn" bind:this={filesBtn} aria-label="Files in this chat" title="Files in this chat" aria-expanded={filesOpen}
      onclick={() => (filesOpen = !filesOpen)}><Icon name="folder" /></button>
    {#if group}
      <button class="callbtn" aria-label="People in the group" title="People in the group" onclick={() => (groupOpen = true)}><Icon name="people" /></button>
    {/if}
    {#if !isWeb && contact}
      <button class="callbtn" aria-label="Shared files" title="Files in the vault"
        onclick={() => (app.vault = { contact: chat })}><Icon name="vault" /></button>
      <button class="callbtn" aria-label="Call" title={cantCall ?? `Call ${title}`} disabled={!!cantCall}
        onclick={startCall}><Icon name="phone" /></button>
    {/if}
    {#if contact}<Badge state={contact.state} />{/if}
  </header>
  {#if contact && ((call && call.phase !== "incoming") || ended)}
    <CallBar {contact} call={call && call.phase !== "incoming" ? call : null} {ended} />
  {/if}
  {#if contact && call && (call.phase === "active" || call.phase === "reconnecting") && (call.peer_screen || call.peer_camera || calls.video.screen || calls.video.camera)}
    <VideoStage {contact} {call} />
  {/if}
  {#if pinsOpen}
    <PinsPanel pins={pinned} {who}
      myName={app.me?.name ?? "You"} myAvatar={app.me?.avatar_b64 ?? null}
      onclose={() => (pinsOpen = false)} onjump={(m) => jump(m.id)} toggles={[pinBtn, pinBar]}
      onunpin={(m) => act(() => api.pin(m.id, false))} />
  {/if}

  {#if filesOpen}
    <FilesPanel {chat} nameOf={(key) => (key ? nameOf(key) : title)} toggle={filesBtn} onclose={() => (filesOpen = false)} onjump={jump} onsave={save} />
  {/if}

  {#if showRelay}
    <div class="banner warn" transition:slide={{ duration: d(200) }}>
      <span>⚠</span>
      <span class="copy">{RELAY_COPY}</span>
      <button class="x" aria-label="Dismiss" onclick={() => (app.relayDismissed[chat] = true)}><Icon name="close" size={15} /></button>
    </div>
  {/if}
  {#if contact && app.disk.full.includes(contact.key) && contact.state !== "offline"}
    <div class="banner warn" transition:slide={{ duration: d(200) }}>
      <span class="copy">{title}'s disk is almost full. Files you send wait until there's space.</span>
    </div>
  {/if}
  {#if app.toast}
    <div class="banner ok toast" role="status" transition:slide={{ duration: d(200) }}>✓ {app.toast}</div>
  {/if}

  {#if pinned.length}
    <button class="pinbar" bind:this={pinBar} transition:slide={{ duration: d(160) }} onclick={() => (pinsOpen = true)}>
      <Icon name="pin" size={14} /> <b>Pinned:</b> <span class="ptext">“<EmojiText text={label(pinned[0])} emojis={pinned[0].emojis} />”</span>
      {#if pinned.length > 1}<span class="more">and {pinned.length - 1} more</span>{/if}
    </button>
  {/if}

  <div class="msgwrap">
    <div class="msgs" bind:this={list} {onscroll} onwheel={() => (menu = null)} role="list">
      {#if rows.length === 0}
        <div class="empty" in:fly={{ y: 8, duration: d(220) }}>
          <Avatar name={title} src={contact?.avatar_b64 ?? null} size={64} group={!!group} />
          <p>This is the start of {group ? "" : "your chat with "}<b>{title}</b>.</p>
          <p class="hint">Only {group ? "the people in the group" : "the two of you"} can read it.</p>
        </div>
      {/if}
      {#each drawn as row, i (row.key)}
        {#if i === 0 || dayLabel(drawn[i - 1].ts) !== dayLabel(row.ts)}
          <div class="day">{dayLabel(row.ts)}</div>
        {/if}
        {#if row.line}
          <div class="callline" role="listitem">{callLineText(row.line, title, lineTime(row.ts))}</div>
        {:else if row.added}
          <div class="callline" role="listitem">
            {vaultLineText(row.added, title)}
            {#if !isWeb}<button class="openvault" onclick={() => (app.vault = { contact: chat })}>Open the vault</button>{/if}
          </div>
        {:else if row.m}
        {@const m = row.m}
        <Message
          {m}
          name={who(m).name}
          avatar={who(m).avatar_b64}
          author={author(from + i, i === 0)}
          first={i === 0 || !joined(from + i)}
          last={!joined(from + i + 1)}
          {animate}
          {nameOf}
          readonly={over}
          replyText={snippet(m.reply_to)}
          replyEmojis={m.reply_to ? byId.get(m.reply_to)?.emojis : undefined}
          onreply={() => reply(m)}
          onreact={(emoji, on) => act(() => api.react(m.id, emoji, on))}
          onmenu={(x, y, att) => (menu = { id: m.id, x, y, att })}
          onopen={(att) => openPhoto(m.id, att)}
          onsave={(att) => {
            const a = m.attachments.find((x) => x.id === att);
            if (a) save(m.id, a);
          }}
          onretry={(att) => act(async () => {
            await api.retryAttachment(m.id, att);
            return null;
          })}
          onpicker={(x, y) => showPicker(x, y, m.id)}
          onplay={() => (games.open[chat] = m.id)}
          flash={flash === m.id}
        />
        {/if}
      {/each}
    </div>
    {#if game}
      {#key game.id}<GameView m={game} {latest} onclose={() => delete games.open[chat]} onlatest={() => (latest?.game ? (games.open[chat] = latest.game) : delete games.open[chat], (latest = null))} />{/key}
    {/if}
    {#if pill}
      <button class="pill" transition:fly={{ y: 12, duration: d(180) }} onclick={() => show(null).then(() => toBottom(true))}>↓ New message</button>
    {/if}
  </div>

  <div class="counter">
    {#if length > 3500}<span class="len" class:over={length > MAX_BODY}>{length} / {MAX_BODY}</span>{/if}
    <span class="kept">{(group ?? contact)?.kept ?? 0} / {RETAIN} messages kept · pinned and files don't count</span>
  </div>
  {#if error}<div class="error compose-error" role="alert" transition:slide={{ duration: d(140) }}>{error}</div>{/if}
  {#if over}
    <div class="over">
      <span>You're not in this group any more.</span>
      {#if !isWeb}<button class="btn" onclick={() => (hiding = true)}>Delete this chat</button>{/if}
    </div>
  {:else}
  <div class="compose">
    {#if replyTo || editing}
      <div class="context" transition:slide={{ duration: d(140) }}>
        <span>{editing ? "✎ Editing message · Esc to cancel" : `↪ Replying to “${snippet(replyTo!.id)}”`}</span>
        <button class="x" aria-label="Cancel" onclick={cancelContext}><Icon name="close" size={15} /></button>
      </div>
    {/if}
    {#if chips.length && !editing}
      <AttachChips {chips} onremove={removeChip} />
    {/if}
    {#if card && !editing}
      <div transition:slide={{ duration: d(140) }}>
        <LinkCard p={card} onremove={() => {
          cardOff = card?.url ?? null;
          card = null;
        }} />
      </div>
    {/if}
    {#if commands.length}
      <div class="cmds" role="listbox" aria-label="Commands" transition:slide={{ duration: d(120) }}>
        {#each commands as c, i (c.name)}
          <button class="cmd" role="option" aria-selected={i === at} onpointerenter={() => (at = i)} onclick={() => complete(c)}>
            {#if c.game}<GameIcon id={c.game.id} size={26} />{:else}<span class="slash">{c.sign}</span>{/if}
            <b>/{c.name}</b> <span>{c.hint}</span>
          </button>
        {/each}
      </div>
    {/if}
    <div class="row">
      <button class="attach" aria-label="Attach files" title="Attach files" disabled={chips.length >= MAX_FILES || !!editing}
        onclick={pickFiles}><Icon name="clip" size={20} /></button>
      {#if isWeb}
        <!-- Photos and videos from the camera roll; iOS hands over JPEG and (usually) H.264. -->
        <input class="hidden" type="file" accept="image/*,video/*" multiple bind:this={fileInput}
          onchange={(e) => {
            const input = e.currentTarget;
            addFiles([...(input.files ?? [])]);
            input.value = "";
          }} />
      {/if}
      <button class="emoji" aria-label="Emoji" title="Emoji" aria-expanded={!!picker && !picker.react} aria-haspopup="dialog" data-emoji-opener onclick={openPicker}><Icon name="smile" size={20} /></button>
      {#if !isWeb}
        <button class="gifbtn" aria-label="GIFs" title="GIFs" aria-expanded={!!gifs} aria-haspopup="dialog" data-gif-opener
          disabled={!!editing} onclick={openGifs}>GIF</button>
      {/if}
      <button class="attach" aria-label={turns ? `Games, ${turns} waiting for you` : "Games"} title="Games" aria-haspopup="dialog" disabled={!!editing} class:waits={turns > 0}
        onclick={() => openGames()}><Icon name="games" size={20} /></button>
      <textarea
        bind:this={box}
        bind:value={text}
        onkeydown={keydown}
        onpaste={paste}
        rows="1"
        maxlength={MAX_BODY}
        placeholder={app.sendingPaused ? "Sending is paused until your computer is back" : `Message ${title}…`}
      ></textarea>
      <button class="send" aria-label={editing ? "Save edit" : "Send"}
        disabled={!(text.trim() || (!editing && chips.length)) || (!editing && adding) || app.sendingPaused} onclick={submit}><Icon name={editing ? "check" : "send"} /></button>
    </div>
  </div>
  {/if}
</section>

<style>
  .cmds { max-height: min(300px, 40vh); overflow-y: auto; display: flex; flex-direction: column; gap: 2px; padding: 6px; margin-bottom: 8px; background: var(--panel); border: 1px solid var(--line); border-radius: 12px; }
  .cmd { display: flex; align-items: center; gap: 9px; flex: none; text-align: left; background: none; border: 0; border-radius: 8px; padding: 6px 9px; }
  .cmd[aria-selected="true"] { background: var(--panel2); }
  .cmd > span:last-child { color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .slash { width: 26px; text-align: center; color: var(--dim); font-weight: 700; }
  .waits { position: relative; }
  .waits::after { content: ""; position: absolute; top: 6px; right: 6px; width: 8px; height: 8px; border-radius: 50%; background: var(--ok); }
  .over { display: flex; align-items: center; justify-content: center; gap: 14px; flex-wrap: wrap; padding: 14px 16px; border-top: 1px solid var(--line); color: var(--muted); }
  .askrow { display: flex; justify-content: flex-end; gap: 10px; margin-top: 14px; }
  .main { position: relative; flex: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .back { display: none; background: none; border: 0; color: var(--text); font-size: 30px; line-height: 1; width: 32px; height: 40px;
    margin-left: -8px; border-radius: 8px; flex: none; }
  .back:active { background: var(--panel2); }
  @media (max-width: 600px) {
    .back { display: grid; place-items: center; }
    .head { padding: 0 10px; gap: 8px; }
    /* Phones: a little tighter, so the message box keeps its room beside 📎 and 😊. */
    .main .compose { margin: 0 8px 10px; }
    .main .row { gap: 4px; padding: 6px; }
    .row .attach, .row .emoji { width: 30px; }
    .row .gifbtn { width: 36px; }
  }
  .head { height: 60px; border-bottom: 1px solid var(--line); display: flex; align-items: center; gap: 6px; padding: 0 18px; flex: none; }
  .who { flex: 1; min-width: 0; margin-left: 6px; }
  .who .n { font-weight: 700; font-size: 15px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .who .sub { color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .lock { display: inline-block; vertical-align: -1.5px; }
  .conn { transition: color 200ms ease; }
  .conn.direct { color: var(--ok); } .conn.relay { color: var(--warn); }
  .banner { display: flex; gap: 10px; align-items: center; padding: 9px 18px; font-size: 13px; border-bottom: 1px solid var(--line); flex: none; }
  .banner.warn { background: rgba(242, 184, 75, 0.1); color: #f6cf7f; }
  .banner.ok { background: rgba(63, 207, 142, 0.1); color: #7fe2b3; }
  .copy { flex: 1; min-width: 0; }
  .x { display: grid; place-items: center; padding: 4px; margin-left: auto; background: none; border: 0; opacity: 0.7; border-radius: 6px; transition: opacity 120ms ease; flex: none; }
  .x:hover { opacity: 1; }
  .pinbtn { position: relative; background: none; border: 0; border-radius: 9px; height: 34px; padding: 0 8px; flex: none;
    color: var(--muted); display: flex; align-items: center; gap: 4px; transition: background-color 120ms ease; }
  .pinbtn:hover, .pinbtn.on { background: var(--panel2); color: var(--text); }
  .count { font-size: 11px; font-weight: 700; color: var(--muted); }
  .pinbar { width: 100%; background: none; border-left: 0; border-right: 0; border-top: 0; text-align: left; cursor: pointer; }
  .pinbar:hover { background: var(--panel2); }
  .pinbar { padding: 8px 18px; border-bottom: 1px solid var(--line); color: var(--muted); font-size: 12px; display: flex; gap: 6px; align-items: center; flex: none; min-width: 0; }
  .pinbar b { color: var(--text); flex: none; }
  .ptext { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .more { flex: none; }
  .msgwrap { flex: 1; position: relative; min-height: 0; display: flex; }
  .msgs { flex: 1; overflow-y: auto; overflow-x: clip; padding: 18px; display: flex; flex-direction: column; gap: 12px; }
  .callline { align-self: center; color: var(--muted); font-size: 12px; background: var(--panel2); border: 1px solid var(--line);
    border-radius: 999px; padding: 3px 12px; flex: none; }
  .openvault { background: none; border: 0; padding: 0 0 0 6px; color: var(--accent); font-size: 12px; }
  .openvault:hover { text-decoration: underline; }
  .callbtn { background: none; border: 0; border-radius: 9px; width: 34px; height: 34px; display: grid; place-items: center; color: var(--muted); flex: none;
    transition: background-color 120ms ease; }
  .callbtn:hover:not(:disabled), .callbtn[aria-expanded="true"] { background: var(--panel2); color: var(--text); }
  .callbtn:disabled { opacity: 0.4; cursor: default; }
  .day { align-self: stretch; display: flex; align-items: center; gap: 12px; color: var(--dim); font-size: 11px; font-weight: 600; margin: 6px 0; flex: none; }
  .day::before, .day::after { content: ""; flex: 1; height: 1px; background: var(--line); opacity: 0.6; }
  .empty { margin: auto; text-align: center; color: var(--muted); display: flex; flex-direction: column; align-items: center; gap: 2px; }
  .empty p { margin: 8px 0 0; }
  .empty .hint { color: var(--dim); font-size: 12px; margin: 0; }
  .pill { position: absolute; bottom: 12px; left: 50%; translate: -50% 0; border: 0; border-radius: 999px; padding: 6px 14px; font-size: 12px;
    font-weight: 600; background: var(--accent2); color: #fff; box-shadow: 0 6px 20px rgba(0, 0, 0, 0.4); transition: background-color 120ms ease; }
  .pill:hover { background: var(--accent); }
  .counter { display: flex; gap: 10px; justify-content: flex-end; font-size: 11px; color: var(--dim); margin: 0 22px 6px; flex: none; min-width: 0; }
  .kept { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .len { margin-right: auto; color: var(--warn); }
  .len.over { color: var(--bad); }
  .compose-error { margin: 0 22px 6px; flex: none; }
  .compose { margin: 0 18px 16px; background: var(--panel2); border: 1px solid var(--line); border-radius: 15px; flex: none;
    transition: border-color 120ms ease; }
  .compose:focus-within { border-color: rgba(134, 162, 255, 0.45); }
  .context { display: flex; align-items: center; gap: 8px; padding: 8px 12px 0; color: var(--muted); font-size: 12px; }
  .context span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .row { display: flex; align-items: flex-end; gap: 6px; padding: 8px; }
  .attach { width: 34px; height: 34px; border-radius: 9px; border: 0; background: none; color: var(--muted); display: grid; place-items: center; flex: none;
    transition: background-color 0.12s, color 0.12s; }
  .attach:hover:not(:disabled) { color: var(--text); background: rgba(255, 255, 255, 0.06); }
  .attach:disabled { opacity: 0.3; cursor: default; }
  .hidden { display: none; }
  .emoji { width: 34px; height: 34px; border-radius: 9px; border: 0; background: none; color: var(--muted); display: grid; place-items: center; flex: none;
    transition: background-color 0.12s, color 0.12s; }
  .emoji:hover, .emoji[aria-expanded="true"] { color: var(--text); background: rgba(255, 255, 255, 0.06); }
  .gifbtn { height: 30px; padding: 0 6px; border-radius: 8px; border: 1.5px solid var(--muted); background: none; color: var(--muted);
    font-size: 11px; font-weight: 800; letter-spacing: 0.04em; flex: none; margin: 0 2px; }
  .gifbtn:hover:not(:disabled), .gifbtn[aria-expanded="true"] { color: var(--text); border-color: var(--text); background: var(--panel2); }
  .gifbtn:disabled { opacity: 0.3; }
  textarea { flex: 1; resize: none; background: transparent; border: 0; outline: none; padding: 6px 0; max-height: 160px; field-sizing: content; min-width: 0; }
  textarea::placeholder { color: var(--dim); }
  .send { display: grid; place-items: center; width: 34px; height: 34px; border-radius: 9px; border: 0; background: var(--accent2); color: #fff; flex: none;
    transition: background-color 120ms ease, transform 120ms ease, opacity 120ms ease; }
  .send:hover:not(:disabled) { background: var(--accent); }
  .send:active:not(:disabled) { transform: scale(0.92); }
  .send:disabled { opacity: 0.35; cursor: default; }
</style>
