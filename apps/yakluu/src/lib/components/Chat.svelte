<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { fly, slide } from "svelte/transition";
  import { api, errText, RETAIN } from "../api";
  import { app } from "../app.svelte";
  import { d, motion } from "../motion.svelte";
  import type { ContactView, MessageView } from "../types";
  import Avatar from "./Avatar.svelte";
  import Badge from "./Badge.svelte";
  import ConfirmDelete from "./ConfirmDelete.svelte";
  import Message from "./Message.svelte";
  import MessageMenu from "./MessageMenu.svelte";
  import PinsPanel from "./PinsPanel.svelte";

  let { contact }: { contact: ContactView } = $props();

  const RELAY_COPY =
    "Connected through backup relay: slower connection, calls limited to 720p. Messages are still end-to-end encrypted.";
  const CONN: Record<string, string> = {
    direct: "● Direct connection",
    relay: "● Backup relay",
    connecting: "Connecting…",
    offline: "Offline · messages wait until they're online",
  };
  const MAX_BODY = 4000;

  let text = $state("");
  let error = $state<string | null>(null);
  let replyTo = $state<MessageView | null>(null);
  let editing = $state<MessageView | null>(null);
  let list: HTMLDivElement | undefined = $state();
  let box: HTMLTextAreaElement | undefined = $state();
  let pill = $state(false);
  let menu = $state<{ id: string; x: number; y: number } | null>(null);
  /** The emoji picker: for the message box, or (with `react`) to react to that message. */
  let picker = $state<{ x: number; y: number; react: string | null } | null>(null);
  let EmojiPicker = $state<typeof import("./EmojiPicker.svelte").default | null>(null);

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
    if (await pickerReady()) picker = { x, y, react };
  }
  let confirming = $state<MessageView | null>(null);
  let loadingOlder = false;
  let atBottom = true;

  const msgs = $derived(app.messages[contact.key] ?? []);
  // Every pin in this chat, however old, most recently pinned first.
  const pinned = $derived(app.pins[contact.key] ?? []);
  let pinsOpen = $state(false);
  let pinBtn: HTMLButtonElement | undefined = $state();
  let pinBar: HTMLButtonElement | undefined = $state();
  let flash = $state<string | null>(null);
  let flashTimer: ReturnType<typeof setTimeout> | undefined;

  async function jump(m: MessageView) {
    pinsOpen = false;
    if (!(await app.jumpTo(contact.key, m.id))) {
      error = "Couldn't find that message in this chat's history.";
      return;
    }
    await tick();
    list?.querySelector(`[data-id="${m.id}"]`)?.scrollIntoView({ block: "center" });
    flash = m.id;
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
  const showRelay = $derived(contact.state === "relay" && !app.relayDismissed[contact.key]);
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
  let first = true;
  // Measure where the view is just before the DOM changes, so a scroll event
  // that hasn't fired yet can't leave us following (or not) by mistake.
  $effect.pre(() => {
    msgs.length;
    untrack(() => {
      if (list) atBottom = nearBottom();
    });
  });
  $effect(() => {
    const last = msgs.at(-1);
    const id = last?.id ?? "";
    untrack(() => {
      if (id === newest) return;
      newest = id;
      if (!last) return;
      if (first || atBottom || last.from_me) {
        const smooth = !first;
        first = false;
        tick().then(() => toBottom(smooth));
      } else {
        pill = true;
      }
    });
  });

  async function onscroll() {
    atBottom = nearBottom();
    if (atBottom) pill = false;
    // Near the top: quietly load older messages and keep the view where it was.
    if (list && list.scrollTop < 60 && app.hasOlder[contact.key] && !loadingOlder) {
      loadingOlder = true;
      const before = list.scrollHeight;
      try {
        await app.loadOlder(contact.key);
        await tick();
        list.scrollTop += list.scrollHeight - before;
      } catch (e) {
        error = errText(e);
      } finally {
        loadingOlder = false;
      }
    }
  }

  onMount(() => {
    if (!app.modal) box?.focus();
  });

  let sending = false;
  async function submit() {
    const body = text.trim();
    if (!body || sending || app.sendingPaused) return;
    sending = true;
    error = null;
    const draft = text;
    const target = editing;
    const reply = replyTo;
    // Clear now, so a second Enter can't resend and typing during the send is kept.
    text = "";
    editing = null;
    replyTo = null;
    try {
      if (target) app.upsert(await api.edit(target.id, body));
      else await app.send(contact.key, body, reply?.id ?? null);
    } catch (e) {
      error = errText(e);
      // Put it back so nothing is lost, unless they've already started something new.
      if (!text) {
        text = draft;
        editing = target;
        replyTo = reply;
      }
    } finally {
      sending = false;
    }
  }

  /** Like Discord: start typing anywhere and it goes into the message box. */
  function typeAnywhere(e: KeyboardEvent) {
    if (app.modal || menu || picker || confirming || pinsOpen || e.ctrlKey || e.metaKey || e.altKey || e.key.length !== 1 || e.isComposing) return;
    // Space presses whatever button has focus; it never starts a message.
    if (e.key === " ") return;
    const t = e.target as HTMLElement | null;
    if (t?.closest("input, textarea, select, [contenteditable]")) return;
    // Focus moves before the browser inserts the character, so it lands in the box.
    box?.focus();
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing && e.keyCode !== 229) {
      e.preventDefault();
      submit();
    } else if (e.key === "Escape" && (replyTo || editing)) {
      e.stopPropagation();
      cancelContext();
    } else if (e.key === "ArrowUp" && !text) {
      // Like most chat apps: ↑ in an empty box edits your last message.
      const mine = msgs.findLast((m) => m.from_me);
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
    if (editing) text = "";
    replyTo = editing = null;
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
    editing = m;
    replyTo = null;
    text = m.body;
    tick().then(() => {
      box?.focus();
      box?.setSelectionRange(text.length, text.length);
    });
  }

  function reply(m: MessageView) {
    replyTo = m;
    editing = null;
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
    id === null ? null : (byId.get(id)?.body.split("\n")[0] ?? "Message no longer kept");
</script>

<svelte:window onkeydown={typeAnywhere} />

{#if menu && menuMsg}
  {@const m = menuMsg}
  {#key menu}
  <MessageMenu {m} x={menu.x} y={menu.y} onclose={() => (menu = null)}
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
      onpick={(e) => (target ? act(() => api.react(target, e, true)) : insertEmoji(e))} />
  {/key}
{/if}
{#if confirming && confirmMsg}
  {@const m = confirmMsg}
  <ConfirmDelete body={m.body} oncancel={() => (confirming = null)}
    onconfirm={() => { remove(m); confirming = null; }} />
{/if}

<section class="main">
  <header class="head">
    <button class="back" aria-label="Back to chats" title="Back to chats" onclick={() => app.back()}>‹</button>
    <Avatar name={contact.name} src={contact.avatar_b64} presence={contact.state} />
    <div class="who">
      <div class="n" title={contact.name}>{contact.name}</div>
      <div class="sub">
        🔒 end-to-end encrypted ·
        <span class="conn {contact.state}">{CONN[contact.state]}</span>
      </div>
    </div>
    <button class="pinbtn" class:on={pinsOpen} bind:this={pinBtn} aria-label="Pinned messages" title="Pinned messages"
      aria-expanded={pinsOpen} onclick={() => (pinsOpen = !pinsOpen)}>
      📌{#if pinned.length}<span class="count">{pinned.length}</span>{/if}
    </button>
    <Badge state={contact.state} />
  </header>
  {#if pinsOpen}
    <PinsPanel pins={pinned} name={contact.name} avatar={contact.avatar_b64}
      myName={app.me?.name ?? "You"} myAvatar={app.me?.avatar_b64 ?? null}
      onclose={() => (pinsOpen = false)} onjump={jump} toggles={[pinBtn, pinBar]}
      onunpin={(m) => act(() => api.pin(m.id, false))} />
  {/if}

  {#if showRelay}
    <div class="banner warn" transition:slide={{ duration: d(200) }}>
      <span>⚠</span>
      <span class="copy">{RELAY_COPY}</span>
      <button class="x" aria-label="Dismiss" onclick={() => (app.relayDismissed[contact.key] = true)}>✕</button>
    </div>
  {/if}
  {#if app.toast}
    <div class="banner ok toast" role="status" transition:slide={{ duration: d(200) }}>✓ {app.toast}</div>
  {/if}

  {#if pinned.length}
    <button class="pinbar" bind:this={pinBar} transition:slide={{ duration: d(160) }} onclick={() => (pinsOpen = true)}>
      📌 <b>Pinned:</b> <span class="ptext">“{pinned[0].body}”</span>
      {#if pinned.length > 1}<span class="more">and {pinned.length - 1} more</span>{/if}
    </button>
  {/if}

  <div class="msgwrap">
    <div class="msgs" bind:this={list} {onscroll} onwheel={() => (menu = null)} role="list">
      {#if msgs.length === 0}
        <div class="empty" in:fly={{ y: 8, duration: d(220) }}>
          <Avatar name={contact.name} src={contact.avatar_b64} size={64} />
          <p>This is the start of your chat with <b>{contact.name}</b>.</p>
          <p class="hint">Only the two of you can read it.</p>
        </div>
      {/if}
      {#each msgs as m, i (m.id)}
        {#if i === 0 || dayLabel(msgs[i - 1].ts) !== dayLabel(m.ts)}
          <div class="day">{dayLabel(m.ts)}</div>
        {/if}
        <Message
          {m}
          name={contact.name}
          avatar={contact.avatar_b64}
          replyText={snippet(m.reply_to)}
          onreply={() => reply(m)}
          onreact={(emoji, on) => act(() => api.react(m.id, emoji, on))}
          onmenu={(x, y) => (menu = { id: m.id, x, y })}
          onpicker={(x, y) => showPicker(x, y, m.id)}
          flash={flash === m.id}
        />
      {/each}
    </div>
    {#if pill}
      <button class="pill" transition:fly={{ y: 12, duration: d(180) }} onclick={() => toBottom(true)}>↓ New message</button>
    {/if}
  </div>

  <div class="counter">
    {#if length > 3500}<span class="len" class:over={length > MAX_BODY}>{length} / {MAX_BODY}</span>{/if}
    <span class="kept">{contact.kept} / {RETAIN} messages kept · pinned don't count</span>
  </div>
  {#if error}<div class="error compose-error" role="alert" transition:slide={{ duration: d(140) }}>{error}</div>{/if}
  <div class="compose">
    {#if replyTo || editing}
      <div class="context" transition:slide={{ duration: d(140) }}>
        <span>{editing ? "✎ Editing message · Esc to cancel" : `↪ Replying to “${snippet(replyTo!.id)}”`}</span>
        <button class="x" aria-label="Cancel" onclick={cancelContext}>✕</button>
      </div>
    {/if}
    <div class="row">
      <button class="emoji" aria-label="Emoji" title="Emoji" aria-expanded={!!picker && !picker.react} aria-haspopup="dialog" data-emoji-opener onclick={openPicker}>😊</button>
      <textarea
        bind:this={box}
        bind:value={text}
        onkeydown={keydown}
        rows="1"
        maxlength={MAX_BODY}
        placeholder={app.sendingPaused ? "Sending is paused until your computer is back" : `Message ${contact.name}…`}
      ></textarea>
      <button class="send" aria-label={editing ? "Save edit" : "Send"} disabled={!text.trim() || app.sendingPaused} onclick={submit}>{editing ? "✓" : "➤"}</button>
    </div>
  </div>
</section>

<style>
  .main { position: relative; flex: 1; display: flex; flex-direction: column; min-width: 0; min-height: 0; }
  .back { display: none; background: none; border: 0; color: var(--text); font-size: 30px; line-height: 1; width: 32px; height: 40px;
    margin-left: -8px; border-radius: 8px; flex: none; }
  .back:active { background: var(--panel2); }
  @media (max-width: 600px) {
    .back { display: grid; place-items: center; }
    .head { padding: 0 10px; gap: 8px; }
  }
  .head { height: 58px; border-bottom: 1px solid var(--line); display: flex; align-items: center; gap: 12px; padding: 0 18px; flex: none; }
  .who { flex: 1; min-width: 0; }
  .who .n { font-weight: 700; font-size: 15px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .who .sub { color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .conn { transition: color 200ms ease; }
  .conn.direct { color: var(--ok); } .conn.relay { color: var(--warn); }
  .banner { display: flex; gap: 10px; align-items: center; padding: 9px 18px; font-size: 13px; border-bottom: 1px solid var(--line); flex: none; }
  .banner.warn { background: rgba(242, 184, 75, 0.1); color: #f6cf7f; }
  .banner.ok { background: rgba(63, 207, 142, 0.1); color: #7fe2b3; }
  .copy { flex: 1; min-width: 0; }
  .x { margin-left: auto; background: none; border: 0; opacity: 0.7; border-radius: 6px; transition: opacity 120ms ease; flex: none; }
  .x:hover { opacity: 1; }
  .pinbtn { position: relative; background: none; border: 1px solid transparent; border-radius: 8px; padding: 5px 9px;
    font-size: 15px; color: var(--text); display: flex; align-items: center; gap: 4px; transition: background-color 120ms ease; }
  .pinbtn:hover, .pinbtn.on { background: var(--panel2); border-color: var(--line); }
  .count { font-size: 11px; font-weight: 700; color: var(--muted); }
  .pinbar { width: 100%; background: none; border-left: 0; border-right: 0; border-top: 0; text-align: left; cursor: pointer; }
  .pinbar:hover { background: var(--panel2); }
  .pinbar { padding: 8px 18px; border-bottom: 1px solid var(--line); color: var(--muted); font-size: 12px; display: flex; gap: 6px; align-items: center; flex: none; min-width: 0; }
  .pinbar b { color: var(--text); flex: none; }
  .ptext { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .more { flex: none; }
  .msgwrap { flex: 1; position: relative; min-height: 0; display: flex; }
  .msgs { flex: 1; overflow-y: auto; overflow-x: clip; padding: 18px; display: flex; flex-direction: column; gap: 12px; }
  .day { align-self: center; color: var(--dim); font-size: 11px; text-transform: uppercase; letter-spacing: 0.8px; margin: 4px 0; flex: none; }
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
  .compose { margin: 0 18px 16px; background: var(--panel2); border: 1px solid var(--line); border-radius: 12px; flex: none;
    transition: border-color 120ms ease; }
  .compose:focus-within { border-color: #3b4250; }
  .context { display: flex; align-items: center; gap: 8px; padding: 8px 12px 0; color: var(--muted); font-size: 12px; }
  .context span { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .row { display: flex; align-items: flex-end; gap: 10px; padding: 8px 8px 8px 8px; }
  .emoji { width: 34px; height: 34px; border-radius: 9px; border: 0; background: none; font-size: 20px; flex: none; opacity: 0.75;
    filter: grayscale(0.6); transition: opacity 0.12s, filter 0.12s; }
  .emoji:hover, .emoji[aria-expanded="true"] { opacity: 1; filter: none; background: var(--panel2); }
  textarea { flex: 1; resize: none; background: transparent; border: 0; outline: none; padding: 6px 0; max-height: 160px; field-sizing: content; min-width: 0; }
  textarea::placeholder { color: var(--dim); }
  .send { width: 34px; height: 34px; border-radius: 9px; border: 0; background: var(--accent2); color: #fff; flex: none;
    transition: background-color 120ms ease, transform 120ms ease, opacity 120ms ease; }
  .send:hover:not(:disabled) { background: var(--accent); }
  .send:active:not(:disabled) { transform: scale(0.92); }
  .send:disabled { opacity: 0.35; cursor: default; }
</style>
