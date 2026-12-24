<script lang="ts">
  // The card a question stands on.
  import type { Snippet } from "svelte";
  import { fly } from "svelte/transition";
  import { d } from "../../motion.svelte";
  let { top = "", text, hue = 230, children }: { top?: string; text: string; hue?: number; children?: Snippet } = $props();
</script>

{#key text}
  <div class="card" style:--h={hue} in:fly={{ y: 14, duration: d(220) }}>
    {#if top}<div class="top">{top}</div>{/if}
    <p class:long={text.length > 90}>{text}</p>
    {@render children?.()}
  </div>
{/key}

<style>
  .card { width: 100%; background: linear-gradient(155deg, hsl(var(--h) 52% 36%), hsl(calc(var(--h) + 30) 50% 24%)); border-radius: 20px; padding: 22px 24px; text-align: center;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.3); }
  .top { font-size: 13px; font-weight: 600; opacity: 0.8; margin-bottom: 8px; }
  p { margin: 0; font-size: 22px; line-height: 1.32; font-weight: 650; text-wrap: balance; overflow-wrap: anywhere; }
  p.long { font-size: 18px; }
</style>
