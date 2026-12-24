<script lang="ts">
  import { avatarUrl } from "../avatar";
  import type { ConnState } from "../types";

  let {
    name,
    src = null,
    size = 34,
    presence = null,
    group = false,
  }: { name: string; src?: string | null; size?: number; presence?: ConnState | "me" | null; group?: boolean } = $props();

  const COLORS = ["#c06c84", "#6c5b7b", "#355c7d", "#2a9d8f", "#e76f51", "#8e7dbe", "#3d7ea6"];
  const color = $derived(
    COLORS[[...name].reduce((h, ch) => (h * 31 + ch.codePointAt(0)!) >>> 0, 7) % COLORS.length],
  );
  const initial = $derived(([...name.trim()][0] ?? "?").toUpperCase());
  const online = $derived(presence === "me" || presence === "direct" || presence === "relay");
</script>

<div class="av" class:group style:width="{size}px" style:height="{size}px" style:font-size="{size * 0.4}px" style:background={src ? "transparent" : color}>
  {#if src}<img src={avatarUrl(src)} alt="" />{:else}{initial}{/if}
  {#if presence}<i class:on={online} class:relay={presence === "relay"}></i>{/if}
</div>

<style>
  .av.group { border-radius: 32%; }
  .av { border-radius: 50%; display: grid; place-items: center; font-weight: 700; position: relative; flex: none; color: #fff; }
  img { width: 100%; height: 100%; border-radius: 50%; object-fit: cover; }
  i { position: absolute; right: -1px; bottom: -1px; width: 11px; height: 11px; border-radius: 50%;
    border: 2px solid var(--panel); background: var(--dim); transition: background-color 200ms ease; }
  i.on { background: var(--ok); }
  i.relay { background: var(--warn); }
</style>
