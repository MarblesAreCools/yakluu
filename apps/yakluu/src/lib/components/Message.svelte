<script lang="ts">
  import { fade, fly, scale, slide } from "svelte/transition";
  import { d } from "../motion.svelte";
  import type { MessageView } from "../types";
  import Avatar from "./Avatar.svelte";

  let {
    m, name, avatar, replyText, onreply, onedit, ondelete, onreact, onpin,
  }: {
    m: MessageView; name: string; avatar: string | null; replyText: string | null;
    onreply: () => void; onedit: () => void; ondelete: () => void;
    onreact: (emoji: string, on: boolean) => void; onpin: () => void;
  } = $props();

  const QUICK = ["👍", "❤️", "😂", "😮", "😢", "🔥"];
  let confirmDelete = $state(false);
  let picking = $state(false);

  const groups = $derived.by(() => {
    const map = new Map<string, { emoji: string; count: number; mine: boolean }>();
    for (const r of m.reactions) {
      const g = map.get(r.emoji) ?? { emoji: r.emoji, count: 0, mine: false };
      g.count += 1;
      g.mine ||= r.mine;
      map.set(r.emoji, g);
    }
    return [...map.values()];
  });
  const time = $derived(new Date(m.ts).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" }));
  const full = $derived(new Date(m.ts).toLocaleString());
  const mineReacted = (e: string) => m.reactions.some((r) => r.emoji === e && r.mine);

  function reset() {
    confirmDelete = false;
    picking = false;
  }
</script>

<div class="msg" class:mine={m.from_me} in:fly={{ y: 12, duration: d(180) }} out:slide={{ duration: d(180) }}
  onmouseleave={reset} role="listitem">
  {#if !m.from_me}<Avatar {name} src={avatar} size={30} />{/if}
  <div class="col">
    <div class="bub" class:pinned={m.pinned}>
      {#if replyText !== null}<div class="reply">↪ {replyText}</div>{/if}
      <span class="text">{m.body}</span>
    </div>
    {#if groups.length}
      <div class="reacts" transition:slide={{ duration: d(140) }}>
        {#each groups as g (g.emoji)}
          <button class="react" class:me={g.mine} title={g.mine ? "Remove your reaction" : "React too"}
            in:scale={{ start: 0.6, duration: d(160) }} onclick={() => onreact(g.emoji, !g.mine)}>
            {g.emoji} {g.count}
          </button>
        {/each}
      </div>
    {/if}
    <div class="meta">
      <span title={full}>{time}</span>
      {#if m.edited}<span>· edited</span>{/if}
      {#if m.pinned}<span class="pin" in:fade={{ duration: d(140) }}>· 📌 pinned</span>{/if}
      {#if m.from_me}
        {#key m.status}
          <span class="status {m.status}" in:fade={{ duration: d(200) }}>
            {#if m.status === "delivered"}· ✓✓ delivered{:else if m.status === "waiting"}· ⏳ waiting{:else if m.status === "sending"}· sending…{/if}
          </span>
        {/key}
      {/if}
    </div>
  </div>
  <!-- Sits beside the bubble in space the message reserves, so it never covers another message. -->
  <div class="actions">
    {#if picking}
      {#each QUICK as e, i}
        <button title="React {e}" class:on={mineReacted(e)} in:scale={{ start: 0.5, duration: d(120), delay: d(i * 20) }}
          onclick={() => { onreact(e, !mineReacted(e)); picking = false; }}>{e}</button>
      {/each}
    {:else}
      <button title="Add reaction" onclick={() => (picking = true)}>😊</button>
      <button title="Reply" onclick={onreply}>↪</button>
      <button title={m.pinned ? "Unpin" : "Pin"} onclick={onpin}>📌</button>
      {#if m.from_me}
        <button title="Edit" onclick={onedit}>✎</button>
        {#if confirmDelete}
          <button class="danger" in:scale={{ start: 0.8, duration: d(120) }} onclick={ondelete}>Delete?</button>
        {:else}
          <button title="Delete" onclick={() => (confirmDelete = true)}>🗑</button>
        {/if}
      {/if}
    {/if}
  </div>
</div>

<style>
  .msg { --bar: 190px; display: flex; gap: 10px; max-width: min(75%, calc(100% - var(--bar))); position: relative;
    padding: 2px 4px; border-radius: 10px; transition: background-color 120ms ease; align-self: flex-start; flex: none; }
  .msg:hover { background: rgba(255, 255, 255, 0.025); }
  .msg.mine { align-self: flex-end; flex-direction: row-reverse; }
  .col { min-width: 0; display: flex; flex-direction: column; }
  .mine .col { align-items: flex-end; }
  .bub { background: var(--bubble); padding: 9px 12px; border-radius: 14px; border-top-left-radius: 4px; max-width: 100%;
    transition: box-shadow 200ms ease; }
  .mine .bub { background: var(--accent2); border-top-left-radius: 14px; border-top-right-radius: 4px; }
  .bub.pinned { box-shadow: 0 0 0 1px rgba(242, 184, 75, 0.55); }
  .text { white-space: pre-wrap; overflow-wrap: anywhere; }
  .reply { border-left: 3px solid var(--accent); padding: 2px 8px; margin-bottom: 6px; color: var(--muted); font-size: 12px;
    max-width: 100%; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .mine .reply { border-color: #cdd8ff; color: #dbe3ff; }
  .reacts { display: flex; gap: 4px; margin-top: 6px; flex-wrap: wrap; }
  .mine .reacts { justify-content: flex-end; }
  .react { background: rgba(255, 255, 255, 0.08); border: 1px solid transparent; border-radius: 999px; padding: 1px 8px; font-size: 12px;
    transition: background-color 120ms ease, border-color 120ms ease, transform 120ms ease; }
  .react:hover { transform: scale(1.06); }
  .react.me { border-color: var(--accent); background: rgba(124, 156, 255, 0.18); }
  .meta { font-size: 11px; color: var(--dim); margin-top: 4px; display: flex; gap: 4px; flex-wrap: wrap; }
  .status.delivered { color: var(--ok); } .status.waiting, .status.sending { color: var(--warn); } .pin { color: var(--warn); }
  .actions { position: absolute; top: 2px; display: flex; gap: 2px; background: var(--panel); border: 1px solid var(--line);
    border-radius: 8px; padding: 2px; opacity: 0; pointer-events: none; transform: translateY(2px);
    transition: opacity 120ms ease, transform 120ms ease; z-index: 2; white-space: nowrap; }
  .msg:not(.mine) .actions { left: calc(100% + 6px); }
  .mine .actions { right: calc(100% + 6px); }
  .msg:hover .actions, .msg:focus-within .actions { opacity: 1; pointer-events: auto; transform: none; }
  .actions button { background: none; border: 0; border-radius: 6px; padding: 2px 6px; font-size: 13px; transition: background-color 120ms ease, transform 120ms ease; }
  .actions button:hover, .actions button.on { background: var(--panel2); }
  .actions button:active { transform: scale(0.9); }
  .actions .danger { color: var(--bad); font-weight: 600; }
</style>
