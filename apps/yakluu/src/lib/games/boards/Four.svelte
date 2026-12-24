<script lang="ts">
  import type { BoardProps } from "../board";
  import { COLS, ROWS, type Four, type FourMove } from "../rules/four";

  let { s, me, names, turn, play }: BoardProps<Four, FourMove> = $props();
  let over = $state(-1);
  const full = (c: number) => s.cells[c] !== -1;
</script>

<div class="board" role="group" aria-label="Board">
  {#each { length: COLS } as _, c (c)}
    <button class="col" class:hint={turn && over === c && !full(c)} disabled={!turn || full(c)} aria-label="Column {c + 1}" style:--mine="var(--p{Math.max(me, 0)})"
      onclick={() => play(c)} onpointerenter={() => (over = c)} onpointerleave={() => (over = -1)}>
      {#each { length: ROWS } as _, r (r)}
        {@const i = r * COLS + c}
        {@const who = s.cells[i]}
        <span class="hole">
          {#if who !== -1}<span class="disc" class:last={s.last === i} class:won={s.line.includes(i)} style:--c="var(--p{who})" style:--drop={r + 1}
            role="img" aria-label="{names[who]}, row {r + 1}"></span>{/if}
        </span>
      {/each}
    </button>
  {/each}
</div>

<style>
  .board { display: grid; grid-template-columns: repeat(7, 1fr); width: min(100cqw - 24px, (100cqh - 24px) * 7 / 6, 620px); background: #26356e; border-radius: 4%; padding: 1.2%; }
  .col { display: grid; gap: 0; background: none; border: 0; padding: 0; border-radius: 8px; }
  .col:disabled { cursor: default; }
  .col.hint { background: rgba(255, 255, 255, 0.08); }
  .hole { display: block; aspect-ratio: 1; margin: 7%; border-radius: 50%; background: #151b38; overflow: hidden; }
  .col.hint .hole:not(:has(.disc)):not(:has(+ .hole:not(:has(.disc)))) { background: color-mix(in srgb, var(--mine) 45%, #151b38); }
  .disc { display: block; width: 100%; height: 100%; border-radius: 50%; background: var(--c); box-shadow: inset 0 0 0 0.4em rgba(0, 0, 0, 0.14); }
  .disc.last { animation: drop calc(90ms * var(--drop)) cubic-bezier(0.5, 0, 0.9, 0.6); }
  .disc.won { box-shadow: inset 0 0 0 0.35em #fff; }
  @keyframes drop { from { transform: translateY(calc(-100% * var(--drop))); } }
</style>
