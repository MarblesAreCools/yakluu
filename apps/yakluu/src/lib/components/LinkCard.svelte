<script lang="ts">
  import Icon from "./Icon.svelte";
  import { api } from "../api";
  import { openLink, youtubeId } from "../links";
  import { isWeb } from "../transport";
  import type { LinkPreviewView } from "../types";

  // A link's card: under a message, or above the message box (with ✕ to leave it out).
  // `msg`: the message it's under, whose picture is read when shown.
  let { p, msg, onremove }: { p: LinkPreviewView; msg?: string; onremove?: () => void } = $props();

  let loaded = $state<string | null>(null);
  $effect(() => {
    if (p.image || !p.has_image || !msg) return;
    let gone = false;
    api.previewImage(msg).then((u) => !gone && (loaded = u)).catch(() => {});
    return () => {
      gone = true;
    };
  });
  const image = $derived(p.image ?? loaded);

  const video = $derived(youtubeId(p.url));
  /** The YouTube player loads only once asked for (nothing reaches YouTube before). */
  let playing = $state(false);
  const wide = $derived(!!video || (!!p.width && !!p.height && p.width >= p.height * 1.3 && p.width >= 400));
  const host = $derived.by(() => {
    try {
      return new URL(p.url).hostname.replace(/^www\./, "");
    } catch {
      return p.site;
    }
  });

  function open(e: MouseEvent) {
    e.preventDefault();
    openLink(p.url).catch(() => {});
  }
</script>

<div class="card" class:wide class:draft={!!onremove} role="group" aria-label="Link preview: {p.title || host}">
  <div class="txt">
    <div class="site">{p.site || host}</div>
    {#if p.title}
      <a class="title" href={p.url} title={p.url} onclick={open}>{p.title}</a>
    {:else}
      <a class="title" href={p.url} title={p.url} onclick={open}>{host}</a>
    {/if}
    {#if p.description}<div class="desc">{p.description}</div>{/if}
  </div>
  {#if video && playing}
    <iframe class="player" title={p.title || "YouTube video"} allow="autoplay; encrypted-media; picture-in-picture; fullscreen"
      referrerpolicy="strict-origin-when-cross-origin" allowfullscreen
      sandbox="allow-scripts allow-same-origin allow-presentation allow-popups allow-popups-to-escape-sandbox"
      src="https://www.youtube-nocookie.com/embed/{video}?autoplay=1"></iframe>
  {:else if video && !onremove}
    <button class="play" aria-label="Play video{p.title ? ` ${p.title}` : ''}"
      title={isWeb ? "Opens YouTube" : "Loads the player from YouTube"}
      onclick={() => (isWeb ? openLink(p.url).catch(() => {}) : (playing = true))}>
      {#if image}<img src={image} alt="" />{/if}
      <span class="tri">▶</span>
    </button>
  {:else if image}
    <img class="pic" src={image} alt="" style:aspect-ratio={p.width && p.height ? `${p.width} / ${p.height}` : undefined} />
  {/if}
  {#if onremove}
    <button class="x" aria-label="Remove link preview" title="Send without the preview" onclick={onremove}><Icon name="close" size={14} /></button>
  {/if}
</div>

<style>
  .card { position: relative; display: flex; gap: 10px; margin-top: 6px; padding: 8px 10px; max-width: 420px;
    background: rgba(0, 0, 0, 0.22); border-left: 3px solid var(--accent); border-radius: 8px; align-items: flex-start; }
  .card.wide { flex-direction: column; }
  .card.draft { margin: 0 0 6px; max-width: none; padding-right: 34px; background: var(--panel2); }
  .txt { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .site { font-size: 11px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .title { color: #9db4ff; font-weight: 600; text-decoration: none; overflow-wrap: anywhere;
    display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
  .title:hover { text-decoration: underline; }
  .desc { font-size: 12.5px; color: var(--muted); display: -webkit-box; -webkit-line-clamp: 3; line-clamp: 3;
    -webkit-box-orient: vertical; overflow: hidden; }
  .draft .desc { -webkit-line-clamp: 1; line-clamp: 1; }
  .pic { width: 80px; max-height: 80px; object-fit: cover; border-radius: 6px; flex: none; }
  .wide .pic { width: 100%; max-height: 220px; }
  .draft .pic { width: 48px; max-height: 48px; }
  .play { position: relative; width: 100%; aspect-ratio: 16 / 9; border: 0; padding: 0; border-radius: 6px; overflow: hidden;
    background: #000; display: grid; place-items: center; cursor: pointer; }
  .play img { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: cover; }
  .tri { position: relative; width: 54px; height: 38px; border-radius: 10px; background: rgba(220, 0, 0, 0.9); color: #fff;
    display: grid; place-items: center; font-size: 18px; }
  .play:hover .tri { background: #f00; }
  .player { width: 100%; aspect-ratio: 16 / 9; border: 0; border-radius: 6px; background: #000; }
  .x { position: absolute; top: 6px; right: 6px; background: none; border: 0; color: var(--muted); border-radius: 6px;
    width: 24px; height: 24px; }
  .x:hover { background: var(--panel); color: var(--text); }
</style>
