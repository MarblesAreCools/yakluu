<script lang="ts" module>
  import type { AttachmentView } from "../types";
  export type Photo = { msg: string; att: AttachmentView };
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";
  import { onMount, untrack } from "svelte";
  import { fade } from "svelte/transition";
  import { d } from "../motion.svelte";
  import { source } from "../media";

  let { photos, start, onclose, onsave }: {
    /** Every photo in the chat, oldest first. */
    photos: Photo[];
    start: number;
    onclose: () => void;
    onsave: (p: Photo) => void;
  } = $props();

  let index = $state(untrack(() => start));
  let el: HTMLDivElement | undefined = $state();
  const photo = $derived(photos[Math.min(index, photos.length - 1)]);

  onMount(() => {
    const opener = document.activeElement as HTMLElement | null;
    el?.focus();
    return () => opener?.focus?.();
  });

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape") onclose();
    else if (e.key === "ArrowRight") index = Math.min(photos.length - 1, index + 1);
    else if (e.key === "ArrowLeft") index = Math.max(0, index - 1);
    else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<svelte:window onkeydown={keydown} />

{#if photo}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_click_events_have_key_events -->
  <div class="viewer" role="dialog" aria-modal="true" aria-label="Photo viewer" tabindex="-1" bind:this={el}
    transition:fade={{ duration: d(140) }} onclick={(e) => e.target === e.currentTarget && onclose()}>
    <header>
      <span class="name" title={photo.att.name}>{photo.att.name}</span>
      <span class="count">{index + 1} of {photos.length}</span>
      <button onclick={() => onsave(photo)}>Save</button>
      <button aria-label="Close" title="Close (Esc)" onclick={onclose}><Icon name="close" size={18} /></button>
    </header>
    {#key photo.att.id}
      {#await source(photo.msg, photo.att) then src}
        <img {src} alt={photo.att.name} in:fade={{ duration: d(120) }} />
      {/await}
    {/key}
    {#if index > 0}
      <button class="nav prev" aria-label="Previous photo" onclick={() => index--}>‹</button>
    {/if}
    {#if index < photos.length - 1}
      <button class="nav next" aria-label="Next photo" onclick={() => index++}>›</button>
    {/if}
  </div>
{/if}

<style>
  .viewer { position: fixed; inset: 0; z-index: 40; background: rgba(0, 0, 0, 0.88); display: flex; align-items: center;
    justify-content: center; outline: none; }
  header { position: absolute; top: 0; left: 0; right: 0; display: flex; align-items: center; gap: 12px; padding: calc(12px + env(safe-area-inset-top, 0px)) 16px 12px;
    background: linear-gradient(rgba(0, 0, 0, 0.6), transparent); color: #fff; }
  .name { flex: 1; min-width: 0; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .count { color: #bbb; font-size: 13px; flex: none; }
  header button { flex: none; background: rgba(255, 255, 255, 0.12); border: 0; color: #fff; border-radius: 8px; padding: 6px 12px; }
  header button:hover { background: rgba(255, 255, 255, 0.22); }
  img { max-width: calc(100vw - 120px); max-height: calc(100vh - 100px); object-fit: contain; }
  .nav { position: absolute; top: 50%; translate: 0 -50%; width: 44px; height: 64px; border: 0; border-radius: 10px;
    background: rgba(255, 255, 255, 0.1); color: #fff; font-size: 32px; }
  .nav:hover { background: rgba(255, 255, 255, 0.2); }
  .prev { left: 12px; } .next { right: 12px; }
  @media (max-width: 600px) { img { max-width: 100vw; } }
</style>
