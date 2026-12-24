<script lang="ts">
  import { app } from "../app.svelte";
  import { onDestroy } from "svelte";
  import { onDropped, present, setPlaying, sizeText, source } from "../media";
  import { isWeb } from "../transport";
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
  /** Phone: videos are read from the computer only once tapped (then kept in memory). */
  let wanted = $state<Record<string, boolean>>({});
  let loaded = $state<Record<string, number>>({});
  const tapToPlay = (a: AttachmentView) => isWeb && a.kind === "video" && !wanted[a.id];
  const load = (a: AttachmentView) =>
    source(m.id, a, false, (done) => (loaded[a.id] = Math.floor((done * 100) / Math.max(1, a.size))));
  // One promise per video, so a change to the message (a reaction, a pin) doesn't
  // rebuild the player and stop it.
  const players = new Map<string, Promise<[string, string | undefined]>>();
  const player = (a: AttachmentView) => {
    let p = players.get(a.id);
    if (!p) {
      p = Promise.all([load(a), a.has_thumb ? source(m.id, a, true) : Promise.resolve(undefined)]);
      players.set(a.id, p);
    }
    return p;
  };
  // Phone: a video whose bytes were let go of (to make room for others) goes back
  // to its Play button, and is read again when tapped.
  const stop = onDropped((key) => {
    if (!players.delete(key)) return;
    wanted[key] = false;
    loaded[key] = 0;
  });
  const mine = new Set<string>();
  const playingNow = (id: string, on: boolean) => {
    setPlaying(id, on);
    if (on) mine.add(id);
    else mine.delete(id);
  };
  onDestroy(() => {
    stop();
    for (const id of mine) setPlaying(id, false);
  });

  const pct = (a: AttachmentView) => {
    const p = app.progress[a.id];
    return p && p.done < p.total ? Math.floor((p.done * 100) / Math.max(1, p.total)) : null;
  };
  /** Phones read small GIFs whole, so they move (the small preview is a still). */
  const wholeGif = (a: AttachmentView) => a.mime === "image/gif" && a.size <= 4 * 1024 * 1024;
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
          <!-- Phones show the small preview here; the whole photo is read when it's opened. -->
          {#await source(m.id, a, isWeb && a.has_thumb && !wholeGif(a)) then src}
            <img {src} alt={a.name} style:aspect-ratio={ratio(a)} onerror={() => (broken[a.id] = true)} />
          {/await}
        </button>
      {:else if inline(a) && present(a) && tapToPlay(a)}
        <button class="play" aria-label="Play {a.name}" onclick={() => (wanted[a.id] = true)}>
          {#if a.has_thumb}
            {#await source(m.id, a, true) then src}<img {src} alt="" style:aspect-ratio={ratio(a)} />{/await}
          {/if}
          <span class="tri">▶</span><span class="size">{sizeText(a.size)}</span>
        </button>
      {:else if inline(a) && present(a) && a.kind === "video"}
        {#await player(a)}
          <div class="progress loading">
            <div class="bar" role="progressbar" aria-label="Loading {a.name}" aria-valuemin="0" aria-valuemax="100"
              aria-valuenow={loaded[a.id] ?? 0}><span style:width="{loaded[a.id] ?? 0}%"></span></div>
            <span class="pct">{loaded[a.id] ?? 0}%</span>
          </div>
        {:then [src, poster]}
          <!-- svelte-ignore a11y_media_has_caption -->
          <video controls preload="metadata" autoplay={isWeb} playsinline {src} {poster} style:aspect-ratio={ratio(a)}
            onplay={() => playingNow(a.id, true)} onpause={() => playingNow(a.id, false)}
            onended={() => playingNow(a.id, false)} onerror={() => (broken[a.id] = true)}></video>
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
            {#if broken[a.id] && a.kind === "video"}Can't play this video here · {/if}{sizeText(a.size)}{#if app.disk.waiting.includes(a.id)} · waiting for space on your disk{/if}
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
  .play { position: relative; display: grid; place-items: center; width: 100%; min-height: 120px; padding: 0; border: 0;
    background: #000; color: #fff; }
  .play img { grid-area: 1 / 1; }
  .tri { grid-area: 1 / 1; width: 48px; height: 48px; border-radius: 50%; background: rgba(0, 0, 0, 0.6); display: grid;
    place-items: center; font-size: 20px; }
  .size { position: absolute; right: 8px; bottom: 6px; font-size: 11px; background: rgba(0, 0, 0, 0.6); padding: 1px 6px; border-radius: 6px; }
  .progress.loading { min-height: 60px; }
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
