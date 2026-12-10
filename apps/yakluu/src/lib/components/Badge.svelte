<script lang="ts">
  import { fade } from "svelte/transition";
  import { d } from "../motion.svelte";
  import type { ConnState } from "../types";

  let { state }: { state: ConnState } = $props();
  const LABEL: Record<ConnState, string> = { direct: "DIRECT", relay: "RELAY", offline: "OFFLINE", connecting: "CONNECTING" };
</script>

<!-- The old and new badges sit in the same grid cell and cross-fade. -->
<span class="stack">
  {#key state}
    <span class="badge {state}" in:fade={{ duration: d(180) }} out:fade={{ duration: d(180) }}>{LABEL[state]}</span>
  {/key}
</span>

<style>
  .stack { display: inline-grid; justify-items: end; }
  .badge { grid-area: 1 / 1; font-size: 10px; padding: 2px 6px; border-radius: 999px; font-weight: 700; letter-spacing: 0.3px; white-space: nowrap; }
  .direct { background: rgba(63, 207, 142, 0.14); color: var(--ok); }
  .relay { background: rgba(242, 184, 75, 0.15); color: var(--warn); }
  .offline, .connecting { background: #2a2e37; color: var(--dim); }
</style>
