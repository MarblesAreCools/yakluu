<script lang="ts">
  // Video in a call: their screen big, their camera as a tile, our camera as
  // a small mirrored preview, and a note while we share our screen.
  import { onDestroy } from "svelte";
  import { slide } from "svelte/transition";
  import { calls } from "../calls.svelte";
  import { d } from "../motion.svelte";
  import type { CallView, ContactView, VideoKind } from "../types";

  let { contact, call }: { contact: ContactView; call: CallView } = $props();

  let el: HTMLDivElement | undefined = $state();
  /** In-window full screen, where the system's isn't available. */
  let expanded = $state(false);

  const big: VideoKind | null = $derived(call.peer_screen ? "screen" : call.peer_camera ? "camera" : null);
  const tile = $derived(big === "screen" && !!call.peer_camera);

  /** Puts their `kind` canvas here while this element exists. */
  const theirs = (kind: VideoKind, label: string) => (node: HTMLElement) => {
    const c = calls.watch?.canvas(kind);
    if (!c) return;
    c.setAttribute("role", "img");
    c.setAttribute("aria-label", label);
    node.appendChild(c);
    return () => c.remove();
  };

  const preview = (v: HTMLVideoElement) => {
    v.srcObject = calls.cameraStream;
    return () => (v.srcObject = null);
  };

  async function fullScreen() {
    if (document.fullscreenElement) {
      await document.exitFullscreen().catch(() => {});
      return;
    }
    if (expanded) {
      expanded = false;
      return;
    }
    try {
      if (!el?.requestFullscreen) throw new Error("no full screen");
      await el.requestFullscreen();
    } catch {
      expanded = true;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && expanded) expanded = false;
  }
  onDestroy(() => {
    if (document.fullscreenElement === el) document.exitFullscreen().catch(() => {});
  });
</script>

<svelte:window onkeydown={onKey} />

<div class="stage" class:expanded role="region" aria-label="Video" bind:this={el} ondblclick={fullScreen}
  transition:slide={{ duration: d(160) }}>
  {#if big}
    {#if calls.watch?.unsupported[big]}
      <div class="cant">This video can't be played here.</div>
    {:else}
      {#key big}
        <div class="main" {@attach theirs(big, big === "screen" ? `${contact.name}'s screen` : `${contact.name}'s camera`)}></div>
      {/key}
    {/if}
  {/if}
  {#if calls.video.screen}
    <div class="note" class:alone={!big}>🖥️ You're sharing your screen</div>
  {/if}
  <div class="tiles">
    {#if tile}
      {#if calls.watch?.unsupported.camera}
        <div class="tile cant">This video can't be played here.</div>
      {:else}
        <div class="tile" {@attach theirs("camera", `${contact.name}'s camera`)}></div>
      {/if}
    {/if}
    {#if calls.cameraStream}
      <div class="tile me" role="img" aria-label="Your camera">
        <!-- svelte-ignore a11y_media_has_caption -->
        <video muted autoplay playsinline {@attach preview}></video>
      </div>
    {/if}
  </div>
  {#if big}
    <button class="full" title="Full screen" onclick={fullScreen}>⛶ Full screen</button>
  {/if}
</div>

<style>
  .stage { position: relative; background: #000; border-bottom: 1px solid var(--line); flex: none;
    height: 42vh; min-height: 140px; display: flex; align-items: center; justify-content: center; overflow: hidden; }
  .stage:fullscreen, .stage.expanded { height: 100vh; border: 0; }
  .stage.expanded { position: fixed; inset: 0; z-index: 50; }
  .main { width: 100%; height: 100%; display: flex; align-items: center; justify-content: center; }
  .main :global(canvas) { max-width: 100%; max-height: 100%; object-fit: contain; }
  .cant { color: var(--muted); font-size: 13px; padding: 12px; text-align: center; }
  .note { position: absolute; top: 8px; left: 10px; background: rgba(0, 0, 0, 0.6); color: #fff; font-size: 12px;
    padding: 4px 8px; border-radius: 6px; }
  .note.alone { position: static; background: none; color: var(--muted); font-size: 13px; }
  .tiles { position: absolute; right: 10px; bottom: 10px; display: flex; gap: 8px; align-items: flex-end; }
  .tile { width: 160px; height: 120px; background: #111; border-radius: 8px; overflow: hidden; border: 1px solid #333;
    display: flex; align-items: center; justify-content: center; }
  .tile :global(canvas) { width: 100%; height: 100%; object-fit: cover; }
  .tile.cant { font-size: 11px; padding: 6px; }
  .me { width: 120px; height: 90px; }
  .me video { width: 100%; height: 100%; object-fit: cover; transform: scaleX(-1); }
  .full { position: absolute; top: 8px; right: 10px; background: rgba(0, 0, 0, 0.6); color: #fff; border: 1px solid #444;
    border-radius: 6px; padding: 4px 8px; font-size: 12px; }
</style>
