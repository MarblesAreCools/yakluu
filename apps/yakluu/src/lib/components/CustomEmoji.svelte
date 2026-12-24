<script lang="ts">
  import { customEmojis } from "../customEmoji.svelte";

  /** One custom emoji: its picture, or `:name:` until the picture is here. */
  let { name, hash, size = "1.4em" }: { name: string; hash: string; size?: string } = $props();
  const url = $derived(customEmojis.urls[hash]);
  $effect(() => customEmojis.want(hash));
</script>

{#if url}<img class="ce" src={url} alt=":{name}:" title=":{name}:" draggable="false" style:width={size} style:height={size} />{:else}:{name}:{/if}

<style>
  .ce { object-fit: contain; vertical-align: -0.3em; display: inline-block; }
</style>
