<script lang="ts">
  import Icon from "./Icon.svelte";
  import { onMount, untrack } from "svelte";
  import { scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { api, errText } from "../api";
  import { savedGifUrl } from "../media";
  import { d } from "../motion.svelte";
  import type { ExtrasSettings, GifKind, GifResult, SavedGif, Staged } from "../types";

  // Opens with its bottom-left corner at (x, y), moved to fit the window.
  // `onsend` sends the GIF once it's staged; the picker then closes.
  let { x, y, onsend, onclose }: { x: number; y: number; onsend: (s: Staged) => Promise<void>; onclose: () => void } = $props();

  const SEARCH_NOTE =
    "Searches go to KLIPY, which sees what you search for and your internet address. GIFs you send travel to the other person like photos.";

  type Tab = "search" | GifKind;
  const MARGIN = 8;
  let el: HTMLDivElement | undefined = $state();
  let searchBox: HTMLInputElement | undefined = $state();
  let left = $state(untrack(() => x));
  let top = $state(untrack(() => y));
  let settings = $state<ExtrasSettings | null>(null);
  const canSearch = $derived(!!settings?.gif_available && !!settings?.gif_search);
  let tab = $state<Tab | null>(null);
  let query = $state("");
  let results = $state<GifResult[]>([]);
  let next = $state<string | null>(null);
  let loading = $state(false);
  let saved = $state<Record<GifKind, SavedGif[]>>({ favorite: [], upload: [] });
  let error = $state<string | null>(null);
  /** The GIF being downloaded or sent. */
  let busy = $state<string | null>(null);
  /** Search results starred this time. */
  let starred = $state<Record<string, boolean>>({});
  /** Search results being saved now. */
  let starring = $state<Record<string, boolean>>({});

  // Only the latest search's answer is shown.
  let seq = 0;
  async function search(more = false) {
    const n = ++seq;
    loading = true;
    error = null;
    try {
      const page = await api.gifSearch(query.trim(), more ? next : null);
      if (n !== seq) return;
      results = more ? [...results, ...page.results] : page.results;
      next = page.next;
    } catch (e) {
      if (n === seq) error = errText(e);
    } finally {
      if (n === seq) loading = false;
    }
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  function typed() {
    clearTimeout(timer);
    timer = setTimeout(() => search(), 350);
  }

  async function load(kind: GifKind) {
    try {
      saved[kind] = await api.gifSaved(kind);
    } catch (e) {
      error = errText(e);
    }
  }

  function show(t: Tab) {
    tab = t;
    error = null;
    if (t === "search") {
      if (!results.length) search();
    } else load(t);
  }

  async function send(id: string, stage: () => Promise<Staged>) {
    if (busy) return;
    busy = id;
    error = null;
    try {
      await onsend(await stage());
      onclose();
    } catch (e) {
      error = errText(e);
    } finally {
      busy = null;
    }
  }

  async function star(r: GifResult) {
    if (starring[r.id] || starred[r.id]) return;
    error = null;
    starring[r.id] = true;
    try {
      await api.gifFavoriteHit(r.id);
      starred[r.id] = true;
    } catch (e) {
      error = errText(e);
    } finally {
      starring[r.id] = false;
    }
  }

  async function remove(kind: GifKind, g: SavedGif) {
    error = null;
    try {
      await api.gifRemove(g.id);
      saved[kind] = saved[kind].filter((x) => x.id !== g.id);
    } catch (e) {
      error = errText(e);
    }
  }

  async function upload() {
    error = null;
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const picked = await open({ multiple: true, directory: false, title: "Add GIFs", filters: [{ name: "GIF", extensions: ["gif"] }] });
      const paths = picked === null ? [] : Array.isArray(picked) ? picked : [picked];
      if (!paths.length) return;
      await api.gifUpload(paths);
      await load("upload");
    } catch (e) {
      error = errText(e);
    }
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      e.preventDefault();
      onclose();
    }
  }

  onMount(() => {
    if (el) {
      const { width, height } = el.getBoundingClientRect();
      left = Math.min(Math.max(MARGIN, x), innerWidth - MARGIN - width);
      top = y - height >= MARGIN ? y - height : Math.min(y, innerHeight - MARGIN - height);
      top = Math.max(MARGIN, top);
    }
    el?.focus();
    api
      .extrasSettings()
      .then((s) => {
        settings = s;
        show(s.gif_available && s.gif_search ? "search" : "favorite");
        if (tab === "search") queueMicrotask(() => searchBox?.focus());
      })
      .catch((e) => {
        error = errText(e);
        show("favorite");
      });
    const away = (e: PointerEvent) => {
      const t = e.target as Element | null;
      if (el && !el.contains(t) && !t?.closest("[data-gif-opener]")) onclose();
    };
    addEventListener("pointerdown", away, true);
    addEventListener("resize", onclose);
    return () => {
      clearTimeout(timer);
      removeEventListener("pointerdown", away, true);
      removeEventListener("resize", onclose);
    };
  });

  const ratio = (w: number | null, h: number | null) => (w && h ? `${w} / ${h}` : "1 / 1");
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div class="picker" role="dialog" aria-label="GIFs" tabindex="-1" bind:this={el} onkeydown={keydown}
  style:left="{left}px" style:top="{top}px" transition:scale={{ start: 0.96, duration: d(120), easing: cubicOut }}>
  <div class="tabs" role="tablist">
    {#if canSearch}
      <button role="tab" aria-selected={tab === "search"} onclick={() => show("search")}>Search</button>
    {/if}
    <button role="tab" aria-selected={tab === "favorite"} onclick={() => show("favorite")}>⭐ Favorites</button>
    <button role="tab" aria-selected={tab === "upload"} onclick={() => show("upload")}>Uploads</button>
  </div>
  {#if tab === "search"}
    <div class="top">
      <input bind:this={searchBox} bind:value={query} oninput={typed} type="search" placeholder="Search KLIPY"
        aria-label="Search GIFs" />
    </div>
  {:else if tab === "upload"}
    <div class="top"><button class="add" onclick={upload}>＋ Add GIF files</button></div>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
  <div class="body">
    {#if tab === "search"}
      {#if !results.length && !loading && !error}<p class="none">No GIFs found</p>{/if}
      <div class="grid">
        {#each results as r (r.id)}
          <div class="cell">
            <button class="gif" aria-label="Send GIF {r.title}" title={r.title} disabled={!!busy}
              style:aspect-ratio={ratio(r.width, r.height)} onclick={() => send(r.id, () => api.gifPick(r.id))}>
              <img src={r.thumb} alt={r.title} />
              {#if busy === r.id}<span class="wait">Sending…</span>{/if}
            </button>
            <button class="corner" class:on={starred[r.id]} aria-label="Add {r.title} to favorites"
              title={starred[r.id] ? "In favorites" : "Add to favorites"} disabled={starred[r.id] || starring[r.id]} onclick={() => star(r)}>★</button>
          </div>
        {/each}
      </div>
      {#if loading}<p class="none">Loading…</p>{:else if next}
        <button class="more" onclick={() => search(true)}>More</button>
      {/if}
    {:else if tab}
      {@const kind = tab}
      {#if !saved[kind].length}
        <p class="none">
          {kind === "favorite" ? "No favorites yet. Star a GIF in search, or right-click a GIF in the chat." : "No uploads yet. Add GIF files from this computer."}
        </p>
      {/if}
      <div class="grid">
        {#each saved[kind] as g (g.id)}
          <div class="cell">
            <button class="gif" aria-label="Send GIF {g.name}" title={g.name} disabled={!!busy}
              style:aspect-ratio={ratio(g.width, g.height)} onclick={() => send(g.id, () => api.gifSendSaved(g.id))}>
              <img src={savedGifUrl(g.id)} alt={g.name} />
              {#if busy === g.id}<span class="wait">Sending…</span>{/if}
            </button>
            <button class="corner" aria-label="Remove {g.name}" title="Remove" onclick={() => remove(kind, g)}><Icon name="close" size={14} /></button>
          </div>
        {/each}
      </div>
    {/if}
  </div>
  {#if tab === "search"}<p class="note">{SEARCH_NOTE}</p>{/if}
</div>

<style>
  .picker { position: fixed; z-index: 40; width: min(380px, calc(100vw - 16px)); height: min(440px, calc(100dvh - 16px));
    display: flex; flex-direction: column; background: #111318; border: 1px solid var(--line); border-radius: 12px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5); outline: none; overflow: hidden; }
  .tabs { display: flex; gap: 4px; padding: 6px; border-bottom: 1px solid var(--line); }
  .tabs button { flex: 1; background: none; border: 0; color: var(--muted); border-radius: 6px; padding: 6px; font-size: 13px; }
  .tabs button[aria-selected="true"] { background: var(--panel2); color: var(--text); }
  .top { padding: 8px; border-bottom: 1px solid var(--line); display: flex; }
  input { flex: 1; min-width: 0; background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; color: var(--text);
    padding: 6px 10px; font: inherit; font-size: 13px; outline: none; }
  input:focus { border-color: var(--accent); }
  .add { flex: 1; background: var(--panel2); border: 1px dashed var(--line); color: var(--text); border-radius: 8px; padding: 6px; }
  .body { flex: 1; overflow-y: auto; padding: 8px; overscroll-behavior: contain; }
  .grid { columns: 2; column-gap: 6px; }
  .cell { position: relative; break-inside: avoid; margin-bottom: 6px; }
  .gif { display: block; width: 100%; padding: 0; border: 0; border-radius: 6px; overflow: hidden; background: var(--panel2);
    position: relative; cursor: pointer; }
  .gif img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .gif:hover { outline: 2px solid var(--accent); }
  .wait { position: absolute; inset: 0; display: grid; place-items: center; background: rgba(0, 0, 0, 0.55); font-size: 12px; }
  .corner { position: absolute; top: 4px; right: 4px; width: 26px; height: 26px; border-radius: 50%; border: 0;
    background: rgba(0, 0, 0, 0.6); color: #fff; font-size: 13px; opacity: 0; transition: opacity 120ms ease; }
  .cell:hover .corner, .corner:focus-visible, .corner.on { opacity: 1; }
  .corner.on { color: #ffcc4d; }
  .more { width: 100%; background: var(--panel2); border: 0; color: var(--text); border-radius: 8px; padding: 6px; }
  .none { color: var(--muted); text-align: center; margin: 30px 10px; font-size: 13px; }
  .error { color: var(--bad, #ff8a8a); font-size: 12.5px; margin: 6px 10px 0; }
  .note { margin: 0; padding: 6px 10px; font-size: 11px; color: var(--dim); border-top: 1px solid var(--line); }
</style>
