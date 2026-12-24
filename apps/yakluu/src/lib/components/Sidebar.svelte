<script lang="ts">
  import Icon from "./Icon.svelte";
  import { flip } from "svelte/animate";
  import { fly, scale } from "svelte/transition";
  import { app } from "../app.svelte";
  import { games } from "../games/games.svelte";
  import { calls } from "../calls.svelte";
  import { d } from "../motion.svelte";
  import type { ChatItem } from "../types";
  import Avatar from "./Avatar.svelte";
  import EmojiText from "./EmojiText.svelte";
  import Badge from "./Badge.svelte";
  import { errText } from "../api";
  import { mediaPreview } from "../media";
  import { isWeb } from "../transport";
  import { vault } from "../vault.svelte";

  let notifyError = $state<string | null>(null);
  async function enableNotifications() {
    notifyError = null;
    try {
      await app.notify?.enable();
    } catch (e) {
      notifyError = errText(e);
    }
  }

  const IDLE: Record<string, string> = {
    direct: "Online",
    relay: "Online · relay",
    connecting: "Connecting…",
    offline: "Offline",
  };

  /** Today's by the hour, then the day, then the date. */
  function when(ts: number): string {
    const t = new Date(ts);
    const midnight = new Date().setHours(0, 0, 0, 0);
    if (ts >= midnight) return t.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
    const days = Math.round((midnight - new Date(ts).setHours(0, 0, 0, 0)) / 86_400_000);
    if (days === 1) return "Yesterday";
    return t.toLocaleDateString([], days < 7 ? { weekday: "long" } : { month: "short", day: "numeric" });
  }

  /** The last message as a one-line preview, or the connection state. */
  function preview(c: ChatItem): string {
    const m = app.messages[c.key]?.at(-1);
    if (!m) return c.contact ? IDLE[c.contact.state] : `${c.group!.members.length} people`;
    const text = mediaPreview(m) ?? m.body.replace(/\s+/g, " ");
    if (m.from_me) return `You: ${text}`;
    return c.group ? `${app.personIn(c.group, m.from).name}: ${text}` : text;
  }
</script>

<aside class="side">
  <div class="brand"><div class="lock"><Icon name="lock" size={14} /></div>YaKluu</div>
  {#if !isWeb}
    {@const fresh = app.vault ? 0 : vault.fresh.size}
    <button class="vaultbtn" class:on={!!app.vault} aria-label={fresh ? `Vault, ${fresh} new` : "Vault"} aria-pressed={!!app.vault}
      title="Files you share with your contacts" onclick={() => (app.vault = app.vault ? null : { contact: null })}>
      <Icon name="vault" /> Vault
      {#if fresh}<span class="unread" in:scale={{ start: 0.4, duration: d(180) }}>{fresh > 99 ? "99+" : fresh}</span>{/if}
    </button>
  {/if}
  <div class="sect">
    <span>Chats</span>
    {#if !isWeb}
      {#if app.contacts.length}
        <button class="plus" aria-label="New group" title="New group" onclick={() => (app.modal = "group")}><Icon name="people" size={17} /></button>
      {/if}
      <button class="plus" aria-label="Add contact" title="Add contact" onclick={() => (app.modal = "add")}><Icon name="plus" size={17} /></button>
    {/if}
  </div>
  {#if app.notify}
    <div class="notify">
      <button class="btn primary" onclick={enableNotifications}><Icon name="bell" size={16} /> Turn on notifications</button>
      {#if notifyError}<p class="err" role="alert">{notifyError}</p>{/if}
    </div>
  {/if}
  <nav class="list">
    {#each app.sorted as c (c.key)}
      {@const unread = app.unread[c.key] ?? 0}
      <button class="dm" class:on={!app.vault && app.selected === c.key} class:bold={unread > 0} onclick={() => app.select(c.key)}
        animate:flip={{ duration: d(220) }} in:fly={{ x: -16, duration: d(200) }}>
        <Avatar name={c.name} src={c.contact?.avatar_b64 ?? null} presence={c.contact?.state ?? null} group={!!c.group} />
        <div class="t">
          <div class="row">
            <span class="n">{c.name}</span>
            {#if calls.with(c.key)}<span class="incall" role="img" aria-label="In a call" title="In a call"><Icon name="phone" size={11} /></span>{/if}
            {#if games.waiting(c.key).length}<span class="incall" role="img" aria-label="A game waits for you" title="A game waits for you"><Icon name="games" size={13} /></span>{/if}
            {#if c.contact && (c.contact.state === "relay" || c.contact.state === "connecting")}<Badge state={c.contact.state} />{/if}
            {#if app.messages[c.key]?.length}{@const ts = app.messages[c.key].at(-1)!.ts}<time title={new Date(ts).toLocaleString()}>{when(ts)}</time>{/if}
          </div>
          <div class="row">
            <span class="sub"><EmojiText text={preview(c)} emojis={app.messages[c.key]?.at(-1)?.emojis} /></span>
            {#if unread > 0}
              <span class="unread" aria-label="{unread} unread" in:scale={{ start: 0.4, duration: d(180) }}>{unread > 99 ? "99+" : unread}</span>
            {/if}
          </div>
        </div>
      </button>
    {:else}
      <p class="none">No chats yet.</p>
    {/each}
  </nav>
  <div class="me">
    <Avatar name={app.me?.name || "You"} src={app.me?.avatar_b64 ?? null} presence="me" />
    <div class="t">
      <div class="n">{app.me?.name || "Set your name"}</div>
      {#if isWeb}
        <div class="sub">On your phone</div>
      {:else}
        <div class="sub" title="Closing the window keeps YaKluu running in the tray">Online</div>
      {/if}
    </div>
    <button class="iconbtn" aria-label="Settings" title="Settings" onclick={() => (app.modal = "settings")}><Icon name="gear" size={17} /></button>
  </div>
</aside>

<style>
  .incall { color: var(--ok); background: rgba(63, 207, 142, 0.18); border-radius: 999px; padding: 3px 6px; flex: none; }
  time { color: var(--dim); font-size: 11px; flex: none; }
  .bold time { color: var(--accent); }
  .side { width: 248px; background: var(--panel); border-right: 1px solid var(--line); display: flex; flex-direction: column; flex: none; min-height: 0; }
  .brand { padding: 16px; font-weight: 700; letter-spacing: 0.3px; display: flex; align-items: center; gap: 8px; }
  .lock { width: 26px; height: 26px; border-radius: 8px; color: #fff; background: linear-gradient(135deg, var(--accent2), #9a6bff); box-shadow: 0 2px 10px rgba(110, 107, 255, 0.35); display: grid; place-items: center; font-size: 12px; }
  .sect { padding: 10px 12px 6px 16px; color: var(--dim); font-size: 11px; text-transform: uppercase; letter-spacing: 0.8px; display: flex; justify-content: space-between; align-items: center; }
  .sect span { flex: 1; }
  .plus { display: grid; place-items: center; background: none; border: 0; color: var(--muted); font-size: 16px; border-radius: 6px; width: 26px; height: 26px; transition: background-color 120ms ease, color 120ms ease, transform 160ms ease; }
  .plus:hover { background: var(--panel2); color: var(--text); transform: scale(1.1); }
  .vaultbtn { color: var(--muted); display: flex; align-items: center; gap: 10px; margin: 0 8px 4px; padding: 8px 10px; border: 0; border-radius: 8px; background: none;
    text-align: left; font-weight: 600; transition: background-color 120ms ease; }
  .vaultbtn:hover { background: rgba(255, 255, 255, 0.04); }
  .vaultbtn:hover, .vaultbtn.on { color: var(--text); }
  .vaultbtn.on { background: var(--panel2); }
  .vaultbtn .unread { margin-left: auto; background: var(--accent2); }
  .list { flex: 1; overflow-y: auto; overflow-x: clip; min-height: 0; }
  .dm { display: flex; align-items: center; gap: 11px; padding: 9px 10px; margin: 2px 8px; border-radius: 11px; width: calc(100% - 16px);
    background: transparent; border: 0; text-align: left; transition: background-color 120ms ease; }
  .dm:hover { background: rgba(255, 255, 255, 0.04); }
  .dm.on { background: linear-gradient(90deg, rgba(110, 139, 255, 0.17), rgba(110, 139, 255, 0.07)); }
  .t { flex: 1; min-width: 0; }
  .row { display: flex; align-items: center; gap: 6px; min-width: 0; }
  .n { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; flex: 1; min-width: 0; }
  .sub { color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; flex: 1; min-width: 0; }
  .bold .sub { color: var(--text); }
  .unread { flex: none; min-width: 18px; height: 18px; padding: 0 5px; border-radius: 9px; background: var(--accent2); color: #fff;
    font-size: 11px; font-weight: 700; display: grid; place-items: center; }
  .notify { padding: 4px 12px 8px; }
  .notify .btn { width: 100%; display: flex; align-items: center; justify-content: center; gap: 8px; }
  .err { color: var(--bad); font-size: 12px; margin: 6px 2px 0; }
  @media (max-width: 600px) {
    .side { width: 100%; border-right: 0; padding-top: env(safe-area-inset-top); padding-bottom: env(safe-area-inset-bottom); }
    .dm { padding: 12px 10px; }
  }
  .none { color: var(--dim); padding: 4px 16px; font-size: 13px; }
  .me { border-top: 1px solid var(--line); padding: 12px; display: flex; align-items: center; gap: 10px; }
  .me .t .n { display: block; }
  .iconbtn { width: 32px; height: 32px; border-radius: 9px; display: grid; place-items: center; background: none; color: var(--muted);
    border: 0; transition: background-color 120ms ease, transform 200ms ease; flex: none; }
  .iconbtn:hover { background: var(--panel2); color: var(--text); transform: rotate(30deg); }
</style>
