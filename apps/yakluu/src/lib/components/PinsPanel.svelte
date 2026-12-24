<script lang="ts">
  import Icon from "./Icon.svelte";
  import { mediaPreview } from "../media";
  import { onMount } from "svelte";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { d } from "../motion.svelte";
  import type { MessageView } from "../types";
  import Avatar from "./Avatar.svelte";
  import EmojiText from "./EmojiText.svelte";

  let {
    pins, who, myName, myAvatar, onclose, onjump, onunpin, toggles = [],
  }: {
    /** The controls that open and close the panel; clicks on them aren't "outside". */
    toggles?: (HTMLElement | undefined)[];
    pins: MessageView[]; /** Who wrote it, if not me. */
    who: (m: MessageView) => { name: string; avatar_b64: string | null }; myName: string; myAvatar: string | null;
    onclose: () => void; onjump: (m: MessageView) => void; onunpin: (m: MessageView) => void;
  } = $props();

  let el: HTMLDivElement | undefined = $state();
  const when = (ts: number) =>
    new Date(ts).toLocaleString([], { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });

  onMount(() => {
    const opener = document.activeElement as HTMLElement | null;
    el?.focus();
    const away = (e: PointerEvent) => {
      const t = e.target as Node;
      // The 📌 button and the pinned bar toggle it themselves.
      if (el && !el.contains(t) && !toggles.some((b) => b?.contains(t))) onclose();
    };
    addEventListener("pointerdown", away, true);
    // On the window, so Esc still works after the focused row was unpinned and removed.
    addEventListener("keydown", keydown);
    return () => {
      removeEventListener("pointerdown", away, true);
      removeEventListener("keydown", keydown);
      const now = document.activeElement;
      const free = !now || now === document.body || !!el?.contains(now);
      if (free && opener && document.contains(opener) && opener !== document.body) opener.focus();
    };
  });

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }
</script>

<div class="panel" role="dialog" aria-label="Pinned messages" tabindex="-1" bind:this={el}
  transition:fly={{ y: -6, duration: d(140), easing: cubicOut }}>
  <div class="top"><span>Pinned messages</span><button class="x" aria-label="Close" onclick={onclose}><Icon name="close" size={16} /></button></div>
  <div class="list">
    {#each pins as m (m.id)}
      {@const by = m.from_me ? { name: myName, avatar_b64: myAvatar } : who(m)}
      <div class="pin">
        <button class="go" title="Jump to message" onclick={() => onjump(m)}>
          <Avatar name={by.name} src={by.avatar_b64} size={28} />
          <span class="txt">
            <span class="meta"><b>{by.name}</b> {when(m.ts)}</span>
            <span class="body"><EmojiText text={m.body || (mediaPreview(m) ?? "")} emojis={m.emojis} /></span>
          </span>
        </button>
        <button class="unpin" onclick={() => onunpin(m)}>Unpin</button>
      </div>
    {:else}
      <p class="empty">No pinned messages yet. Right-click a message and choose Pin message.</p>
    {/each}
  </div>
</div>

<style>
  .panel { position: absolute; top: 62px; right: 14px; z-index: 25; width: min(420px, calc(100% - 28px));
    max-height: min(520px, calc(100% - 80px)); display: flex; flex-direction: column; background: #111318;
    border: 1px solid var(--line); border-radius: 12px; box-shadow: 0 14px 36px rgba(0, 0, 0, 0.5); outline: none; }
  .top { display: flex; justify-content: space-between; align-items: center; padding: 12px 14px;
    border-bottom: 1px solid var(--line); font-weight: 600; font-size: 14px; }
  .x { background: none; border: 0; color: var(--muted); font-size: 14px; padding: 2px 6px; border-radius: 6px; }
  .x:hover { color: var(--text); background: var(--panel2); }
  .list { overflow-y: auto; padding: 8px; display: flex; flex-direction: column; gap: 6px; }
  .pin { display: flex; align-items: flex-start; gap: 6px; background: var(--panel2); border-radius: 10px; padding: 4px;
    transition: background-color 120ms ease; }
  .pin:hover { background: #262a33; }
  .go { flex: 1; min-width: 0; display: flex; gap: 10px; align-items: flex-start; background: none; border: 0;
    padding: 6px; text-align: left; color: var(--text); border-radius: 8px; }
  .txt { min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .meta { font-size: 11px; color: var(--muted); }
  .meta b { color: var(--text); font-size: 13px; margin-right: 4px; }
  .body { font-size: 14px; white-space: pre-wrap; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 4;
    line-clamp: 4; -webkit-box-orient: vertical; overflow: hidden; }
  .unpin { flex: none; margin: 6px; background: none; border: 1px solid var(--line); color: var(--muted); font-size: 12px;
    padding: 4px 8px; border-radius: 6px; opacity: 0; transition: opacity 120ms ease; }
  .pin:hover .unpin, .unpin:focus-visible { opacity: 1; }
  .unpin:hover { color: var(--text); border-color: var(--muted); }
  .empty { color: var(--muted); font-size: 13px; text-align: center; padding: 22px 12px; margin: 0; }
</style>
