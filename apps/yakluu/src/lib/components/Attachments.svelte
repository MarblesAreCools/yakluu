<script lang="ts">
  import { app } from "../app.svelte";
  import { present, sizeText, source } from "../media";
  import type { AttachmentView, MessageView } from "../types";

  let { m, onopen, onsave, onretry }: {
    m: MessageView;
    /** Opens a photo in the viewer. */
    onopen: (att: string) => void;
    onsave: (att: string) => void;
    onretry: (att: string) => void;
  } = $props();

  /** Pictures or videos this screen couldn't show: they become file cards. */
  let broken = $state<Record<string, boolean>>({});

  const pct = (a: AttachmentView) => {
    const p = app.progress[a.id];
    return p && p.done < p.total ? Math.floor((p.done * 100) / Math.max(1, p.total)) : null;
  };
  const inline = (a: AttachmentView) => a.kind !== "file" && !broken[a.id];
  const icon = (a: AttachmentView) => (a.kind === "image" ? "🖼" : a.kind === "video" ? "🎬" : "📄");
  const ratio = (a: AttachmentView) => (a.width && a.height ? `${a.width} / ${a.height}` : undefined);
</script>

<div class="atts" class:one={m.attachments.length === 1}>
  {#each m.attachments as a (a.id)}
    {@const p = pct(a)}
    <div class="att" class:card={!(inline(a) && (present(a) || a.has_thumb)) || a.state === "failed"}
      role="group" aria-label={a.name} data-att={a.id}>
      {#if a.state === "failed"}
        <span class="ic">⚠</span>
        <div class="info">
          <div class="name" title={a.name}>{a.name}</div>
          <div class="sub bad">Couldn't receive this file.</div>
        </div>
        <button class="btn" onclick={() => onretry(a.id)}>Retry</button>
      {:else if inline(a) && present(a) && a.kind === "image"}
        <button class="photo" aria-label="Open photo {a.name}" onclick={() => onopen(a.id)}>
          {#await source(m.id, a) then src}
            <img {src} alt={a.name} style:aspect-ratio={ratio(a)} onerror={() => (broken[a.id] = true)} />
          {/await}
        </button>
      {:else if inline(a) && present(a) && a.kind === "video"}
        {#await Promise.all([source(m.id, a), a.has_thumb ? source(m.id, a, true) : Promise.resolve(undefined)]) then [src, poster]}
          <!-- svelte-ignore a11y_media_has_caption -->
          <video controls preload="metadata" {src} {poster} style:aspect-ratio={ratio(a)}
            onerror={() => (broken[a.id] = true)}></video>
        {:catch}
          <span class="sub">Couldn't load this video.</span>
        {/await}
      {:else if inline(a) && a.has_thumb}
        <!-- On its way: the small preview, until the whole file is here. -->
        {#await source(m.id, a, true) then src}
          <img class="waiting" {src} alt={a.name} style:aspect-ratio={ratio(a)} />
        {/await}
      {:else}
        <span class="ic">{icon(a)}</span>
        <div class="info">
          <div class="name" title={a.name}>{a.name}</div>
          <div class="sub">
            {#if broken[a.id] && a.kind === "video"}Can't play this video here · {/if}{sizeText(a.size)}
          </div>
        </div>
        {#if present(a)}<button class="btn" onclick={() => onsave(a.id)}>Save</button>{/if}
      {/if}
      {#if p !== null && a.state !== "failed"}
        <div class="progress">
          <div class="bar" role="progressbar" aria-label="{m.from_me ? 'Sending' : 'Receiving'} {a.name}"
            aria-valuemin="0" aria-valuemax="100" aria-valuenow={p}><span style:width="{p}%"></span></div>
          <span class="pct">{p}%</span>
        </div>
      {/if}
    </div>
  {/each}
</div>

<style>
  .atts { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 4px; margin-bottom: 4px; width: min(360px, 62vw); max-width: 100%; }
  .atts.one { grid-template-columns: minmax(0, 1fr); }
  .att { position: relative; border-radius: 10px; overflow: hidden; background: rgba(0, 0, 0, 0.25); min-width: 0; }
  .att.card { display: flex; align-items: center; gap: 10px; padding: 8px 10px; flex-wrap: wrap; grid-column: 1 / -1; }
  .photo { display: block; width: 100%; padding: 0; border: 0; background: none; cursor: zoom-in; }
  img, video { display: block; width: 100%; max-height: 320px; object-fit: cover; background: #000; }
  .one img, .one video { object-fit: contain; }
  img.waiting { filter: blur(6px) brightness(0.8); }
  .ic { font-size: 22px; flex: none; }
  .info { flex: 1; min-width: 0; }
  .name { font-weight: 600; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub { font-size: 11px; color: var(--muted); }
  .sub.bad { color: var(--bad); }
  .btn { flex: none; border: 1px solid var(--line); background: var(--panel2); border-radius: 7px; padding: 4px 10px; font-size: 12px; color: var(--text); }
  .btn:hover { background: #2a2f3a; }
  .progress { display: flex; align-items: center; gap: 8px; padding: 6px 8px; font-size: 11px; color: var(--muted); width: 100%; }
  .att:not(.card) .progress { position: absolute; left: 0; right: 0; bottom: 0; background: rgba(0, 0, 0, 0.55); color: #fff; }
  .bar { flex: 1; height: 4px; border-radius: 2px; background: rgba(255, 255, 255, 0.15); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 200ms ease; }
  .pct { flex: none; font-variant-numeric: tabular-nums; }
</style>
