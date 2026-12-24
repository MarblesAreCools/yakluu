<script lang="ts">
  import Icon from "./Icon.svelte";
  import { onMount, untrack } from "svelte";
  import { fly } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { api, errText } from "../api";
  import { app } from "../app.svelte";
  import { present, sizeText, source } from "../media";
  import { d } from "../motion.svelte";
  import { isWeb } from "../transport";
  import type { AttachmentView, FileView } from "../types";

  let { chat, nameOf, onclose, onjump, onsave, toggle }: {
    chat: string;
    /** Who sent it, if not me. */
    nameOf: (key: string | null) => string;
    onclose: () => void;
    /** Shows the message a file came with. */
    onjump: (msg: string) => void;
    onsave: (msg: string, a: AttachmentView) => void;
    /** The button that opens and closes the panel; a click on it isn't "outside". */
    toggle?: HTMLElement;
  } = $props();

  type Kind = "media" | "file" | null;
  const KINDS: [Kind, string][] = [[null, "All"], ["media", "Photos & videos"], ["file", "Files"]];
  const SEARCH_WAIT_MS = 200;

  let kind = $state<Kind>(null);
  let query = $state("");
  let files = $state<FileView[]>([]);
  let next = $state<string | null>(null);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let el: HTMLDivElement | undefined = $state();
  let search: HTMLInputElement | undefined = $state();
  let asked = 0;
  let loadingMore = false;

  /** `keep`: something changed, so refresh the newest and leave the rest. */
  async function load(keep: boolean) {
    const n = ++asked;
    try {
      const page = await api.files(chat, query, kind, null);
      if (n !== asked) return;
      const last = page.files.at(-1);
      const ids = new Set(page.files.map((f) => f.id));
      const older = keep && page.next && last ? files.filter((f) => f.ts <= last.ts && !ids.has(f.id)) : [];
      files = [...page.files, ...older];
      if (!older.length) next = page.next;
      error = null;
    } catch (e) {
      if (n === asked) error = errText(e);
    }
    if (n === asked) loaded = true;
  }

  async function more() {
    if (!next || loadingMore) return;
    loadingMore = true;
    const n = asked;
    try {
      const page = await api.files(chat, query, kind, next);
      if (n !== asked) return;
      const ids = new Set(files.map((f) => f.id));
      files = [...files, ...page.files.filter((f) => !ids.has(f.id))];
      next = page.next;
    } catch (e) {
      error = errText(e);
    } finally {
      loadingMore = false;
    }
  }

  // The first look and another kind at once; typing waits for a pause.
  let typed = "";
  $effect(() => {
    const q = query;
    kind;
    const t = setTimeout(() => load(false), q === typed ? 0 : SEARCH_WAIT_MS);
    typed = q;
    return () => clearTimeout(t);
  });
  $effect(() => {
    if (app.filesRev && untrack(() => loaded)) untrack(() => load(true));
  });

  function onscroll(e: Event) {
    const l = e.currentTarget as HTMLElement;
    if (l.scrollHeight - l.scrollTop - l.clientHeight < 300) more();
  }

  /** Pictures are read once they're near the screen: a phone gets them over the network. */
  let seen = $state<Record<string, boolean>>({});
  function near(node: HTMLElement, id: string) {
    const o = new IntersectionObserver((l) => {
      if (!l.some((x) => x.isIntersecting)) return;
      seen[id] = true;
      o.disconnect();
    }, { rootMargin: "200px" });
    o.observe(node);
    return { destroy: () => o.disconnect() };
  }
  let broken = $state<Record<string, boolean>>({});
  const picture = (f: FileView) => !broken[f.id] && (f.has_thumb || (!isWeb && f.kind === "image" && present(f)));
  const icon = (f: FileView) => (f.kind === "image" ? "🖼" : f.kind === "video" ? "🎬" : "📄");
  const when = (ts: number) => {
    const t = new Date(ts);
    const year = t.getFullYear() === new Date().getFullYear() ? undefined : "numeric";
    return t.toLocaleDateString([], { month: "short", day: "numeric", year });
  };

  onMount(() => {
    const opener = document.activeElement as HTMLElement | null;
    // A phone's keyboard would cover the list.
    if (isWeb) el?.focus();
    else search?.focus();
    const away = (e: PointerEvent) => {
      const t = e.target as Node;
      if (el && !el.contains(t) && !toggle?.contains(t)) onclose();
    };
    addEventListener("pointerdown", away, true);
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
    if (e.key !== "Escape") return;
    e.preventDefault();
    e.stopPropagation();
    onclose();
  }
</script>

<div class="panel" role="dialog" aria-label="Files in this chat" tabindex="-1" bind:this={el}
  transition:fly={{ y: -6, duration: d(140), easing: cubicOut }}>
  <div class="top"><span>Files in this chat</span><button class="x" aria-label="Close" onclick={onclose}><Icon name="close" size={16} /></button></div>
  <div class="find">
    <input type="search" bind:this={search} bind:value={query} placeholder="Search files" aria-label="Search files" autocomplete="off" spellcheck="false" />
    <div class="kinds" role="group" aria-label="Show">
      {#each KINDS as [k, label] (label)}
        <button class:on={kind === k} aria-pressed={kind === k} onclick={() => (kind = k)}>{label}</button>
      {/each}
    </div>
  </div>
  {#if error}<div class="error" role="alert">{error}</div>{/if}
  <ul class="list" {onscroll}>
    {#each files as f (f.id)}
      <li use:near={f.id}>
        <button class="go" title="Show in the chat" aria-label="Show {f.name} in the chat" onclick={() => onjump(f.msg)}>
          <span class="pic">
            {#if picture(f) && seen[f.id]}
              {#await source(f.msg, f, f.has_thumb) then src}<img {src} alt="" onerror={() => (broken[f.id] = true)} />{:catch}{icon(f)}{/await}
            {:else}{icon(f)}{/if}
          </span>
          <span class="txt">
            <span class="name" title={f.name}>{f.name}</span>
            <span class="sub">
              {f.from_me ? (app.me?.name || "You") : nameOf(f.from)} · {when(f.ts)} · {sizeText(f.size)}
              {#if f.state === "fetching"}· on its way{:else if f.state === "failed"}· didn't arrive{/if}
            </span>
          </span>
        </button>
        {#if present(f)}
          <button class="save" aria-label="Save {f.name}" title="Save as…" onclick={() => onsave(f.msg, f)}><Icon name="download" /></button>
        {/if}
      </li>
    {/each}
  </ul>
  {#if loaded && !files.length && !error}
    <p class="empty">{query.trim() || kind ? "No files match." : "No files yet. Photos, videos and files you send each other are listed here, and are never cleared."}</p>
  {/if}
</div>

<style>
  .panel { position: absolute; top: 62px; right: 14px; z-index: 25; width: min(420px, calc(100% - 28px));
    max-height: min(560px, calc(100% - 80px)); display: flex; flex-direction: column; background: #111318;
    border: 1px solid var(--line); border-radius: 12px; box-shadow: 0 14px 36px rgba(0, 0, 0, 0.5); outline: none; }
  .top { display: flex; justify-content: space-between; align-items: center; padding: 12px 14px 0; font-weight: 600; }
  .x { background: none; border: 0; color: var(--muted); padding: 2px 6px; border-radius: 6px; }
  .x:hover { color: var(--text); background: var(--panel2); }
  .find { padding: 10px 14px; border-bottom: 1px solid var(--line); display: flex; flex-direction: column; gap: 8px; }
  input { background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; padding: 8px 10px; width: 100%; }
  input:focus { border-color: var(--accent); outline: none; }
  .kinds { display: flex; gap: 6px; }
  .kinds button { background: none; border: 1px solid var(--line); border-radius: 999px; padding: 3px 11px; font-size: 12px; color: var(--muted);
    transition: background-color 120ms ease, color 120ms ease; }
  .kinds button.on { background: var(--accent2); border-color: var(--accent2); color: #fff; }
  .list { list-style: none; margin: 0; overflow-y: auto; padding: 6px; }
  li { display: flex; align-items: center; border-radius: 10px; transition: background-color 120ms ease; }
  li:hover { background: var(--panel2); }
  .go { flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; background: none; border: 0; padding: 7px 8px; text-align: left; border-radius: 10px; }
  .pic { width: 40px; height: 40px; flex: none; border-radius: 8px; background: var(--panel2); display: grid; place-items: center; font-size: 19px; overflow: hidden; }
  .pic img { width: 40px; height: 40px; object-fit: cover; display: block; }
  .txt { min-width: 0; flex: 1; display: flex; flex-direction: column; gap: 1px; }
  .name { font-weight: 600; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub { font-size: 11px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .save { flex: none; width: 32px; height: 32px; margin-right: 6px; border: 0; border-radius: 8px; background: none; color: var(--muted); font-size: 15px; }
  .save:hover { background: #2a2f3a; color: var(--text); }
  .error { padding: 10px 14px 0; }
  .empty { color: var(--muted); font-size: 13px; text-align: center; padding: 14px 22px 24px; margin: 0; }
</style>
