<script lang="ts" module>
  import type { Staged } from "../types";
  /** A file in the composer; `uploading` (0–100) while it's still on its way to the computer. */
  export type Chip = Staged & { preview?: string; uploading?: number };
</script>

<script lang="ts">
  import Icon from "./Icon.svelte";
  import { slide } from "svelte/transition";
  import { d } from "../motion.svelte";
  import { sizeText } from "../media";

  let { chips, onremove }: { chips: Chip[]; onremove: (c: Chip) => void } = $props();
  const icon = (c: Chip) => (c.kind === "image" ? "🖼" : c.kind === "video" ? "🎬" : "📄");
</script>

<ul class="chips" aria-label="Files to send" transition:slide={{ duration: d(140) }}>
  {#each chips as c (c.id)}
    <li class="chip" title={c.name}>
      {#if c.preview && c.kind === "image"}
        <img src={c.preview} alt="" />
      {:else}
        <span class="ic">{icon(c)}</span>
      {/if}
      <span class="info">
        <span class="name">{c.name}</span>
        <span class="sub">{c.uploading !== undefined ? `Adding… ${c.uploading}%` : sizeText(c.size)}</span>
      </span>
      {#if c.uploading === undefined}
        <button class="x" aria-label="Remove {c.name}" title="Remove" onclick={() => onremove(c)}><Icon name="close" size={14} /></button>
      {/if}
    </li>
  {/each}
</ul>

<style>
  .chips { list-style: none; display: flex; gap: 6px; flex-wrap: wrap; margin: 0; padding: 8px 8px 0; }
  .chip { display: flex; align-items: center; gap: 8px; max-width: 220px; padding: 4px 6px 4px 4px; border: 1px solid var(--line);
    border-radius: 9px; background: var(--panel); }
  img, .ic { width: 34px; height: 34px; border-radius: 6px; flex: none; }
  img { object-fit: cover; }
  .ic { display: grid; place-items: center; font-size: 18px; background: var(--panel2); }
  .info { display: flex; flex-direction: column; min-width: 0; }
  .name { font-size: 12px; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sub { font-size: 11px; color: var(--muted); }
  .x { background: none; border: 0; opacity: 0.7; border-radius: 6px; flex: none; padding: 2px 4px; }
  .x:hover { opacity: 1; background: var(--panel2); }
</style>
