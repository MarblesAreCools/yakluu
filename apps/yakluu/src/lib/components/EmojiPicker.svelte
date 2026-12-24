<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { d } from "../motion.svelte";
  import * as emoji from "../emoji";
  import type { Emoji } from "../emoji";
  import type { CustomEmoji as Custom } from "../types";
  import CustomEmoji from "./CustomEmoji.svelte";

  // Opens with its bottom-left corner at (x, y), moved to fit the window.
  // `forReaction`: only emoji that fit a reaction, and it closes after one pick.
  let {
    x, y, onpick, onclose, forReaction = false, custom = [], theirName = "", onadd,
  }: {
    /** Custom emoji for this chat; picking one gives `:name:`. */
    custom?: Custom[]; theirName?: string;
    /** Desktop: where to add your own. */
    onadd?: () => void;
    x: number; y: number; onpick: (e: string) => void; onclose: () => void; forReaction?: boolean } = $props();

  const MARGIN = 8;
  let el: HTMLDivElement | undefined = $state();
  let body: HTMLDivElement | undefined = $state();
  let searchBox: HTMLInputElement | undefined = $state();
  let left = $state(untrack(() => x));
  let top = $state(untrack(() => y));
  let query = $state("");
  let tone = $state(emoji.getTone());

  const groups = emoji.groups();
  const recent = emoji.recent();
  // A reaction too long in its toned form falls back to the plain one (which always fits).
  const shown = (x: Emoji) => {
    const s = emoji.shown(x, tone);
    return forReaction && !emoji.fitsReaction(s) ? x.e : s;
  };
  const keep = (x: Emoji) => !forReaction || emoji.fitsReaction(shown(x));
  const results = $derived(query.trim() ? emoji.search(query).filter(keep) : null);

  const mine = $derived(custom.filter((c) => c.mine));
  const theirs = $derived(custom.filter((c) => !c.mine));
  /** Search: every word is somewhere in the name. */
  const customResults = $derived.by(() => {
    const words = query.toLowerCase().split(/[\s:]+/).filter(Boolean);
    return words.length ? custom.filter((c) => words.every((w) => c.name.includes(w))) : [];
  });

  function pickCustom(c: Custom) {
    onpick(`:${c.name}:`);
    if (forReaction) onclose();
  }

  function pick(x: Emoji) {
    emoji.remember(x.e);
    onpick(shown(x));
    if (forReaction) onclose();
  }

  function chooseTone(n: number) {
    tone = n;
    emoji.setTone(n);
  }

  function jump(name: string) {
    body?.querySelector(`[data-group="${CSS.escape(name)}"]`)?.scrollIntoView({ block: "start" });
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      e.preventDefault();
      onclose();
    } else if (e.key.length === 1 && e.key !== " " && !e.ctrlKey && !e.metaKey && !e.altKey && e.target !== searchBox) {
      // Typing while on an emoji searches.
      searchBox?.focus();
    }
  }

  onMount(() => {
    if (el) {
      const { width, height } = el.getBoundingClientRect();
      left = Math.min(Math.max(MARGIN, x), innerWidth - MARGIN - width);
      top = y - height >= MARGIN ? y - height : Math.min(y, innerHeight - MARGIN - height);
      top = Math.max(MARGIN, top);
    }
    // Phones: don't pop the keyboard over the emoji.
    if (matchMedia("(pointer: coarse)").matches) el?.focus();
    else searchBox?.focus();
    const away = (e: PointerEvent) => {
      // The button that opened it toggles it itself.
      const t = e.target as Element | null;
      if (el && !el.contains(t) && !t?.closest("[data-emoji-opener]")) onclose();
    };
    addEventListener("pointerdown", away, true);
    addEventListener("resize", onclose);
    return () => {
      removeEventListener("pointerdown", away, true);
      removeEventListener("resize", onclose);
    };
  });
</script>

{#snippet grid(list: Emoji[])}
  <div class="grid">
    {#each list as x (x.e)}
      <button class="emo" title={x.n} aria-label={x.n} onclick={() => pick(x)}>{shown(x)}</button>
    {/each}
  </div>
{/snippet}

{#snippet customGrid(list: Custom[], add: boolean)}
  <div class="grid">
    {#each list as c (c.name)}
      <button class="emo pic" title=":{c.name}:" aria-label=":{c.name}:" onclick={() => pickCustom(c)}><CustomEmoji name={c.name} hash={c.hash} size="28px" /></button>
    {/each}
    {#if add && onadd}<button class="emo add" title="Add your own emoji" aria-label="Add your own emoji" onclick={onadd}>＋</button>{/if}
  </div>
{/snippet}

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div class="picker" role="dialog" aria-label="Emoji" tabindex="-1" bind:this={el} onkeydown={keydown}
  style:left="{left}px" style:top="{top}px" transition:scale={{ start: 0.96, duration: d(120), easing: cubicOut }}>
  <div class="top">
    <input bind:this={searchBox} bind:value={query} type="search" placeholder="Search emoji" aria-label="Search emoji" />
    <div class="tones" role="group" aria-label="Skin tone">
      {#each emoji.TONES as _, n}
        <button class="tone t{n}" aria-label={n ? `Skin tone ${n}` : "Default skin tone"} title={n ? `Skin tone ${n}` : "Default skin tone"}
          aria-pressed={tone === n} onclick={() => chooseTone(n)}></button>
      {/each}
    </div>
  </div>
  {#if !results}
    <div class="tabs">
      {#if recent.length}<button aria-label="Recently used" title="Recently used" onclick={() => jump("Recently used")}>🕘</button>{/if}
      {#if custom.length || onadd}<button aria-label="Custom emoji" title="Custom emoji" onclick={() => jump("Custom emoji")}>⭐</button>{/if}
      {#each groups as g (g.name)}
        <button aria-label={g.name} title={g.name} onclick={() => jump(g.name)}>{g.icon}</button>
      {/each}
    </div>
  {/if}
  <div class="body" bind:this={body}>
    {#if results}
      {#if customResults.length}{@render customGrid(customResults, false)}{/if}
      {#if results.length}{@render grid(results)}{:else if !customResults.length}<p class="none">No emoji found</p>{/if}
    {:else}
      {#if recent.filter(keep).length}
        <section role="group" aria-label="Recently used" data-group="Recently used">
          <h3>Recently used</h3>{@render grid(recent.filter(keep))}
        </section>
      {/if}
      <div data-group="Custom emoji">
        {#if mine.length || onadd}
          <section role="group" aria-label="Your emoji"><h3>Your emoji</h3>{@render customGrid(mine, true)}</section>
        {/if}
        {#if theirs.length}
          <section role="group" aria-label="{theirName}'s emoji"><h3>{theirName}'s emoji</h3>{@render customGrid(theirs, false)}</section>
        {/if}
      </div>
      {#each groups as g (g.name)}
        <section role="group" aria-label={g.name} data-group={g.name}>
          <h3>{g.name}</h3>{@render grid(g.emojis.filter(keep))}
        </section>
      {/each}
    {/if}
  </div>
</div>

<style>
  .picker { position: fixed; z-index: 40; width: min(352px, calc(100vw - 16px)); height: min(400px, calc(100dvh - 16px));
    display: flex; flex-direction: column; background: #111318; border: 1px solid var(--line); border-radius: 12px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5); outline: none; overflow: hidden; }
  .top { display: flex; gap: 8px; align-items: center; padding: 8px; border-bottom: 1px solid var(--line); }
  input { flex: 1; min-width: 0; background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; color: var(--text);
    padding: 6px 10px; font: inherit; font-size: 13px; outline: none; }
  input:focus { border-color: var(--accent); }
  .tones { display: flex; gap: 3px; flex: none; }
  .tone { width: 16px; height: 16px; border-radius: 50%; border: 2px solid transparent; padding: 0; }
  .tone[aria-pressed="true"] { border-color: var(--text); }
  .t0 { background: #ffcc4d; } .t1 { background: #f7dece; } .t2 { background: #f3d2a2; }
  .t3 { background: #d5ab88; } .t4 { background: #af7e57; } .t5 { background: #7c533e; }
  .tabs { display: flex; justify-content: space-between; padding: 4px 6px; border-bottom: 1px solid var(--line); }
  .tabs button { background: none; border: 0; font-size: 18px; padding: 4px; border-radius: 6px; line-height: 1; }
  .tabs button:hover { background: var(--panel2); }
  .body { flex: 1; overflow-y: auto; padding: 4px 8px 8px; overscroll-behavior: contain; }
  h3 { font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.04em; color: var(--muted); margin: 8px 2px 4px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(36px, 1fr)); }
  .emo { background: none; border: 0; font-size: 24px; line-height: 1; padding: 6px 0; border-radius: 8px;
    font-family: "Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji", sans-serif; }
  .emo:hover, .emo:focus-visible { background: var(--panel2); }
  .pic { font-size: 9px; overflow: hidden; white-space: nowrap; min-width: 0; }
  .add { color: var(--muted); font-size: 20px; }
  .none { color: var(--muted); text-align: center; margin-top: 40px; }
</style>
