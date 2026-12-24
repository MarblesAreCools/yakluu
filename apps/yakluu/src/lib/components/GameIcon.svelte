<script lang="ts">
  import { ART } from "../games/art";
  let { id, size = 40 }: { id: string; size?: number } = $props();
  const [path, hue] = $derived(ART[id] ?? ["M12 7v6M12 16.500v.01", 220]);
</script>

<span class="tile" style:--h={hue} style:width="{size}px" style:height="{size}px" aria-hidden="true">
  <svg width={size * 0.62} height={size * 0.62} viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d={path} /></svg>
</span>

<style>
  .tile { display: grid; place-items: center; flex: none; border-radius: 28%; color: #fff;
    background: linear-gradient(150deg, hsl(var(--h) 72% 60%), hsl(calc(var(--h) + 25) 64% 42%)); box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.25); }
</style>
