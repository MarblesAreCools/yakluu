<script lang="ts">
  import Icon from "./Icon.svelte";
  import { onMount, untrack } from "svelte";
  import { scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { d } from "../motion.svelte";
  import { present } from "../media";
  import type { AttachmentView, MessageView } from "../types";

  let {
    m, x, y, att = null, readonly = false, onclose, onreply, onedit, onpin, oncopy, ondelete, onreact, onmore, onsave, onfavorite,
  }: {
    m: MessageView; x: number; y: number; onclose: () => void;
    /** A group I'm no longer in: nothing here can be changed. */
    readonly?: boolean;
    /** The attachment the menu was opened on, if any: offers "Save as…". */
    att?: AttachmentView | null;
    onsave: (att: AttachmentView) => void;
    /** Desktop: keeps a GIF in the GIF picker's favorites. */
    onfavorite?: (att: AttachmentView) => void;
    onreply: () => void; onedit: () => void; onpin: () => void; oncopy: () => void; ondelete: () => void;
    onreact: (emoji: string, on: boolean) => void;
    /** "More reactions": the full emoji picker, from where the menu was. */
    onmore: (x: number, y: number) => void;
  } = $props();

  const QUICK = ["👍", "❤️", "😂", "😮", "😢", "🔥"];
  const MARGIN = 8;
  let el: HTMLDivElement | undefined = $state();
  // Each opening mounts a fresh menu, so the starting point is read once.
  let left = $state(untrack(() => x));
  let top = $state(untrack(() => y));
  const mineReacted = (e: string) => m.reactions.some((r) => r.emoji === e && r.mine);

  onMount(() => {
    const opener = document.activeElement as HTMLElement | null;
    // Keep the whole menu inside the window, flipping up or left near the edges.
    if (el) {
      const { width, height } = el.getBoundingClientRect();
      if (left + width > innerWidth - MARGIN) left = Math.max(MARGIN, x - width);
      if (top + height > innerHeight - MARGIN) top = Math.max(MARGIN, innerHeight - MARGIN - height);
      el.focus();
    }
    const away = (e: PointerEvent) => {
      if (el && !el.contains(e.target as Node)) onclose();
    };
    addEventListener("pointerdown", away, true);
    addEventListener("blur", onclose);
    addEventListener("resize", onclose);
    return () => {
      removeEventListener("pointerdown", away, true);
      removeEventListener("blur", onclose);
      removeEventListener("resize", onclose);
      // Back to whatever opened it (the ⋯ button), unless something new took focus
      // since — like the delete confirm this menu just opened.
      const now = document.activeElement;
      const free = !now || now === document.body || !!el?.contains(now);
      if (free && opener && document.contains(opener) && opener !== document.body) opener.focus();
    };
  });

  const items = () => [...(el?.querySelectorAll<HTMLElement>('[role="menuitem"]') ?? [])];

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const all = items();
      const i = all.indexOf(document.activeElement as HTMLElement);
      const next = e.key === "ArrowDown" ? (i + 1) % all.length : (i <= 0 ? all.length - 1 : i - 1);
      all[next]?.focus();
    } else if (e.key === "Tab") {
      e.preventDefault();
      onclose();
    }
  }

  /** Runs a menu action, then closes the menu (closing first would drop the message the action needs). */
  const pick = (fn: () => void) => () => {
    fn();
    onclose();
  };
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div class="menu" role="menu" tabindex="-1" aria-label="Message actions" bind:this={el}
  style:left="{left}px" style:top="{top}px" onkeydown={keydown}
  transition:scale={{ start: 0.96, duration: d(120), easing: cubicOut }}>
  {#if !readonly}
  <div class="quick" role="group" aria-label="Quick reactions">
    {#each QUICK as e}
      <button title="React {e}" aria-label="React {e}" class:on={mineReacted(e)} onclick={pick(() => onreact(e, !mineReacted(e)))}>{e}</button>
    {/each}
    <button class="more" title="More reactions" aria-label="More reactions" onclick={pick(() => onmore(left, top))}><Icon name="plus" size={16} /></button>
  </div>
  {/if}
  {#if att && present(att)}
    <button role="menuitem" onclick={pick(() => onsave(att))}><span>Save as…</span><span class="ic"><Icon name="download" size={16} /></span></button>
    {#if onfavorite && att.mime === "image/gif"}
      <button role="menuitem" onclick={pick(() => onfavorite(att))}><span>Add to favorite GIFs</span><span class="ic"><Icon name="star" size={16} /></span></button>
    {/if}
  {/if}
  {#if !readonly}
  <button role="menuitem" onclick={pick(onreply)}><span>Reply</span><span class="ic"><Icon name="reply" size={16} /></span></button>
  {#if m.from_me && !m.game}
    <button role="menuitem" onclick={pick(onedit)}><span>Edit message</span><span class="ic"><Icon name="edit" size={16} /></span></button>
  {/if}
  <button role="menuitem" onclick={pick(onpin)}><span>{m.pinned ? "Unpin message" : "Pin message"}</span><span class="ic"><Icon name="pin" size={16} /></span></button>
  {/if}
  {#if m.body}
    <button role="menuitem" onclick={pick(oncopy)}><span>Copy text</span><span class="ic"><Icon name="copy" size={16} /></span></button>
  {/if}
  {#if m.from_me && !readonly}
    <div class="sep" role="separator"></div>
    <button role="menuitem" class="danger" onclick={pick(ondelete)}><span>Delete message</span><span class="ic"><Icon name="trash" size={16} /></span></button>
  {/if}
</div>

<style>
  .menu { position: fixed; z-index: 30; min-width: 210px; padding: 6px; background: #111318; border: 1px solid var(--line);
    border-radius: 10px; box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5); display: flex; flex-direction: column; gap: 2px;
    transform-origin: top left; outline: none; }
  .quick { display: flex; gap: 2px; padding: 2px 2px 6px; margin-bottom: 4px; border-bottom: 1px solid var(--line); }
  .quick button { display: grid; place-items: center; flex: 1; background: var(--panel2); border: 1px solid transparent; border-radius: 8px; padding: 5px 0; font-size: 16px;
    transition: transform 120ms ease, background-color 120ms ease; }
  .quick button:hover, .quick button:focus-visible { transform: scale(1.12); background: #2a2f3a; }
  .quick button.on { border-color: var(--accent); background: rgba(124, 156, 255, 0.18); }
  [role="menuitem"] { display: flex; justify-content: space-between; align-items: center; gap: 16px; background: none; border: 0;
    border-radius: 6px; padding: 8px 10px; font-size: 14px; color: var(--text); text-align: left;
    transition: background-color 100ms ease; }
  [role="menuitem"]:hover, [role="menuitem"]:focus-visible { background: var(--accent2); color: #fff; outline: none; }
  .ic { opacity: 0.8; font-size: 13px; }
  .danger { color: var(--bad); }
  .danger:hover, .danger:focus-visible { background: var(--bad); color: #fff; }
  .sep { height: 1px; background: var(--line); margin: 4px 2px; }
</style>
