<script lang="ts">
  // Over a fast game between rounds: who's here, who won, ready or not.
  import { fade } from "svelte/transition";
  import { d } from "../../motion.svelte";
  import type { Result } from "../engine";
  import type { Room } from "../room.svelte";
  import type { Rounds } from "../rules/rounds";

  let { room, s, me, names, over, how }: { room: Room; s: Rounds; me: number; names: string[]; over: Result | null; /** The controls, in a line. */ how: string } = $props();
  const ready = (i: number) => room.here[i] && room.ready[i] === s.n;
  const missing = $derived(names.filter((_, i) => !room.here[i]));
  let btn: HTMLButtonElement | undefined = $state();
  $effect(() => {
    // Not away from what they're writing.
    if (!document.activeElement?.matches("input, textarea")) btn?.focus();
  });
</script>

{#if room.count > 0}
  <div class="over count" aria-live="assertive">{#key room.count}<b>{room.count}</b>{/key}</div>
{:else if room.round < 0 && !over}
  <div class="over" transition:fade={{ duration: d(120) }}>
    {#if s.n}<h3>{s.last < 0 ? "Nobody won that one" : s.last === me ? "You won that round" : `${names[s.last]} won that round`}</h3>{/if}
    <p>{how}</p>
    <ul>{#each names as name, i (i)}<li class:ready={ready(i)}>{name}: {!room.here[i] ? "not here yet" : ready(i) ? "ready" : "here"}</li>{/each}</ul>
    {#if missing.length}<p class="wait">It starts when {missing.join(" and ")} {missing.length === 1 ? "opens" : "open"} the game too.</p>{/if}
    {#if me >= 0}<button class="btn go" bind:this={btn} disabled={ready(me)} onclick={() => room.setReady(s.n)}>{ready(me) ? "Waiting for the others…" : s.n ? "Next round" : "I'm ready"}</button>{/if}
  </div>
{/if}

<style>
  .over { position: absolute; inset: 0; z-index: 2; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 10px; background: rgba(13, 15, 20, 0.78); border-radius: inherit; text-align: center; padding: 14px; }
  .count { background: rgba(13, 15, 20, 0.35); }
  b { font-size: 90px; animation: pop 900ms ease-out both; }
  @keyframes pop { 0% { transform: scale(1.7); opacity: 0; } 25% { transform: scale(1); opacity: 1; } 100% { opacity: 0.35; } }
  h3 { margin: 0; font-size: 20px; }
  p { margin: 0; color: var(--muted); max-width: 320px; }
  ul { list-style: none; margin: 4px 0; padding: 0; color: var(--muted); }
  .ready { color: var(--ok); }
  .wait { color: var(--warn); }
</style>
