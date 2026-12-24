<script lang="ts">
  import Icon from "./Icon.svelte";
  import { fade, fly, scale, slide } from "svelte/transition";
  import { d } from "../motion.svelte";
  import type { EmojiRef, MessageView } from "../types";
  import { openLink, pieces } from "../links";
  import Attachments from "./Attachments.svelte";
  import LinkCard from "./LinkCard.svelte";
  import Avatar from "./Avatar.svelte";
  import CustomEmoji from "./CustomEmoji.svelte";
  import GameCard from "./GameCard.svelte";
  import EmojiText from "./EmojiText.svelte";

  let {
    m, name, avatar, replyText, replyEmojis, onreply, onreact, onmenu, onpicker, onopen, onsave, onretry, onplay, flash = false, first = true, last = true,
    author = null, nameOf = () => "", readonly = false, animate = () => true,
  }: {
    m: MessageView; name: string; avatar: string | null; replyText: string | null; replyEmojis?: EmojiRef[];
    /** Briefly highlights the message, after jumping to it from the pins panel. */
    flash?: boolean;
    /** Where it stands in a run of messages by one person: the picture goes with the
        first, the time with the last. */
    first?: boolean;
    last?: boolean;
    /** In a group: the name over the first message of a run by one person. */
    author?: string | null;
    /** In a group: what someone is called. */
    nameOf?: (key: string) => string;
    /** A group I'm no longer in. */
    readonly?: boolean;
    /** False while messages come into view by scrolling, rather than arrive. */
    animate?: () => boolean;
    /** Opens the game on this message. */
    onplay: () => void;
    onreply: () => void; onreact: (emoji: string, on: boolean) => void;
    /** Open the emoji picker to react, with its corner at (x, y). */
    onpicker: (x: number, y: number) => void;
    /** Opens the message menu at a point on screen (for an attachment, if one was targeted). */
    onmenu: (x: number, y: number, att?: string) => void;
    onopen: (att: string) => void; onsave: (att: string) => void; onretry: (att: string) => void;
  } = $props();
  const hasAtts = $derived((m.attachments ?? []).length > 0);
  const attAt = (t: EventTarget | null) => (t as HTMLElement | null)?.closest?.("[data-att]")?.getAttribute("data-att") ?? undefined;

  const groups = $derived.by(() => {
    const map = new Map<string, { emoji: string; count: number; mine: boolean; who: string[] }>();
    for (const r of m.reactions) {
      const g = map.get(r.emoji) ?? { emoji: r.emoji, count: 0, mine: false, who: [] };
      g.count += 1;
      g.mine ||= r.mine;
      if (r.who) g.who.push(nameOf(r.who));
      map.set(r.emoji, g);
    }
    return [...map.values()].map((g) => ({ ...g, custom: m.emojis?.find((e) => `:${e.name}:` === g.emoji) }));
  });
  const names = new Intl.ListFormat("en", { type: "conjunction" });
  /** "Sofía and you · Remove your reaction" */
  function reactTitle(g: { mine: boolean; who: string[] }) {
    const act = readonly ? "" : g.mine ? "Remove your reaction" : "React too";
    if (!g.who.length) return act;
    return [names.format(g.mine ? [...g.who, "you"] : g.who), act].filter(Boolean).join(" · ");
  }
  /** "Pablo", or "Pablo and 2 others". */
  const waiting = $derived.by(() => {
    const l = (m.waiting_for ?? []).map(nameOf);
    return l.length > 2 ? `${l[0]} and ${l.length - 1} others` : names.format(l);
  });
  const time = $derived(new Date(m.ts).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }));
  const full = $derived(new Date(m.ts).toLocaleString());

  const showMeta = $derived(last || m.edited || m.pinned || (m.from_me && m.status !== "delivered"));

  // Phones: press and hold a message for its menu.
  const LONG_PRESS_MS = 450;
  const SLOP_PX = 10;
  let press: { x: number; y: number; timer: ReturnType<typeof setTimeout> } | null = null;

  function pressStart(e: PointerEvent) {
    if (e.pointerType === "mouse" || !e.isPrimary) return;
    pressEnd();
    const x = e.clientX;
    const y = e.clientY;
    const att = attAt(e.target);
    press = {
      x,
      y,
      timer: setTimeout(() => {
        press = null;
        onmenu(x, y, att);
      }, LONG_PRESS_MS),
    };
  }

  function pressMove(e: PointerEvent) {
    if (press && Math.hypot(e.clientX - press.x, e.clientY - press.y) > SLOP_PX) pressEnd();
  }

  function pressEnd() {
    if (press) clearTimeout(press.timer);
    press = null;
  }

  function contextmenu(e: MouseEvent) {
    e.preventDefault();
    onmenu(e.clientX, e.clientY, attAt(e.target));
  }

  /** Opens the menu just under a toolbar button. */
  function fromButton(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    onmenu(r.left, r.bottom + 4);
  }
</script>

<div class="msg" class:mine={m.from_me} class:flash class:joined={!first} data-id={m.id} in:fly={{ y: 12, duration: animate() ? d(180) : 0 }} out:slide={{ duration: animate() ? d(180) : 0 }}
  oncontextmenu={contextmenu} onpointerdown={pressStart} onpointermove={pressMove} onpointerup={pressEnd}
  onpointercancel={pressEnd} role="listitem">
  {#if !m.from_me}{#if first}<Avatar {name} src={avatar} size={32} />{:else}<div class="noav"></div>{/if}{/if}
  <div class="col">
    {#if author}<div class="author">{author}</div>{/if}
    <div class="bub" class:pinned={m.pinned} title={showMeta ? undefined : full}>
      {#if replyText !== null}<div class="reply">↪ <EmojiText text={replyText} emojis={replyEmojis} /></div>{/if}
      {#if hasAtts}<Attachments {m} {onopen} {onsave} {onretry} />{/if}
      {#if m.game}<GameCard {m} {onplay} />{:else if m.body || !hasAtts}<span class="text">{#each pieces(m.body) as piece, i (i)}{#if piece.url}<a href={piece.url}
        onclick={(e) => { e.preventDefault(); openLink(piece.url).catch(() => {}); }}>{piece.text}</a>{:else}<EmojiText text={piece.text} emojis={m.emojis} />{/if}{/each}</span>{/if}
      {#if m.preview}<LinkCard p={m.preview} msg={m.id} />{/if}
    </div>
    {#if groups.length}
      <div class="reacts" transition:slide={{ duration: d(140) }}>
        {#each groups as g (g.emoji)}
          <button class="react" class:me={g.mine} title={reactTitle(g)} disabled={readonly}
            in:scale={{ start: 0.6, duration: d(160) }} onclick={() => onreact(g.emoji, !g.mine)}>
            {#if g.custom}<CustomEmoji name={g.custom.name} hash={g.custom.hash} size="16px" />{:else}{g.emoji}{/if} {g.count}
          </button>
        {/each}
      </div>
    {/if}
    {#if showMeta}
    <div class="meta">
      <span title={full}>{time}</span>
      {#if m.edited}<span>· edited</span>{/if}
      {#if m.pinned}<span class="pin" in:fade={{ duration: d(140) }}>· 📌 pinned</span>{/if}
      {#if m.from_me}
        {#key m.status}
          <span class="status {m.status}" in:fade={{ duration: d(200) }}>
            {#if m.status === "delivered"}· ✓✓ delivered{:else if m.status === "waiting"}· ⏳ waiting{#if waiting}{" for "}{waiting}{/if}{:else if m.status === "sending"}· sending…{/if}
          </span>
        {/key}
      {/if}
    </div>
    {/if}
  </div>
  {#if !readonly}
  <!-- Sits beside the bubble in space the message reserves, so it never covers another message. -->
  <div class="actions">
    <button title="Add reaction" aria-label="Add reaction" aria-haspopup="dialog" data-emoji-opener onclick={(e) => {
      const r = e.currentTarget.getBoundingClientRect();
      onpicker(r.left, r.top - 4);
    }}><Icon name="smile" size={17} /></button>
    <button title="Reply" aria-label="Reply" onclick={onreply}><Icon name="reply" size={17} /></button>
    <button title="More" aria-label="More" aria-haspopup="menu" onclick={fromButton}><Icon name="more" size={17} /></button>
  </div>
  {/if}
</div>

<style>
  .msg.flash .bub { animation: flash 1.6s ease-out; }
  @keyframes flash { 0%, 30% { box-shadow: 0 0 0 3px var(--accent); } 100% { box-shadow: 0 0 0 0 transparent; } }
  /* Touch screens: holding a message opens its menu (with Copy), not the system's. */
  @media (pointer: coarse) {
    .msg { -webkit-touch-callout: none; -webkit-user-select: none; user-select: none; }
  }
  .msg { --bar: 120px; display: flex; gap: 10px; max-width: min(75%, calc(100% - var(--bar))); position: relative;
    padding: 2px 4px; border-radius: 10px; transition: background-color 120ms ease; align-self: flex-start; flex: none; }
  /* Close to the one before: the list puts 12px between its rows. */
  .msg.joined { margin-top: -10px; }
  .noav { width: 32px; flex: none; }
  .msg.mine { align-self: flex-end; flex-direction: row-reverse; }
  .col { min-width: 0; display: flex; flex-direction: column; }
  .mine .col { align-items: flex-end; }
  .author { font-size: 12.5px; font-weight: 600; color: var(--muted); margin: 0 0 4px 3px; }
  .bub { background: var(--bubble); padding: 8px 13px; border-radius: 17px; border-top-left-radius: 5px; max-width: 100%;
    transition: box-shadow 200ms ease; }
  .mine .bub { background: linear-gradient(160deg, #5a78f0, #4c64de); border-top-left-radius: 17px; border-top-right-radius: 5px; color: #fff; }
  .bub.pinned { box-shadow: 0 0 0 1px rgba(242, 184, 75, 0.55); }
  .text { white-space: pre-wrap; overflow-wrap: anywhere; }
  .text a { color: #9db4ff; }
  .mine .text a { color: #e6ecff; }
  .reply { border-left: 3px solid var(--accent); padding: 2px 8px; margin-bottom: 6px; color: var(--muted); font-size: 12px;
    max-width: 100%; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .mine .reply { border-color: #cdd8ff; color: #dbe3ff; }
  .reacts { display: flex; gap: 4px; margin-top: 6px; flex-wrap: wrap; }
  .mine .reacts { justify-content: flex-end; }
  .react { background: rgba(255, 255, 255, 0.08); border: 1px solid transparent; border-radius: 999px; padding: 1px 8px; font-size: 12px;
    transition: background-color 120ms ease, border-color 120ms ease, transform 120ms ease; }
  .react:hover { transform: scale(1.06); }
  .react.me { border-color: var(--accent); background: rgba(124, 156, 255, 0.18); }
  .meta { font-size: 11px; color: var(--dim); margin: 4px 3px 0; display: flex; gap: 4px; flex-wrap: wrap; }
  .status.delivered { color: var(--ok); } .status.waiting, .status.sending { color: var(--warn); } .pin { color: var(--warn); }
  .actions { position: absolute; top: 2px; display: flex; gap: 2px; background: var(--panel); border: 1px solid var(--line);
    border-radius: 10px; padding: 2px; box-shadow: 0 4px 14px rgba(0, 0, 0, 0.3); opacity: 0; pointer-events: none; transform: translateY(2px);
    transition: opacity 120ms ease, transform 120ms ease; z-index: 2; white-space: nowrap; }
  .msg:not(.mine) .actions { left: calc(100% + 6px); }
  .mine .actions { right: calc(100% + 6px); }
  .msg:hover .actions, .msg:focus-within .actions { opacity: 1; pointer-events: auto; transform: none; }
  .actions button { display: grid; place-items: center; color: var(--muted); background: none; border: 0; border-radius: 8px; height: 28px; width: 32px; transition: background-color 120ms ease, transform 120ms ease; }
  .actions button:hover { background: var(--panel2); color: var(--text); }
  .actions button:active { transform: scale(0.9); }
</style>
