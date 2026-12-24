<script lang="ts">
  import type { BoardProps } from "../board";
  import { flips, type Reversi, type ReversiMove } from "../rules/reversi";

  let { s, me, names, turn, over, play }: BoardProps<Reversi, ReversiMove> = $props();
  const can = $derived(s.cells.map((_, i) => turn && flips(s.cells, me, i).length > 0));
  const other = $derived(s.cells[s.last] === 0 ? 1 : 0);
  const label = (i: number) => `Row ${(i >> 3) + 1}, column ${(i % 8) + 1}${s.cells[i] !== -1 ? `, ${names[s.cells[i]]}` : can[i] ? ", you can play here" : ""}`;
</script>

<div class="table">
  <div class="board" role="group" aria-label="Board">
    {#each s.cells as who, i (i)}
      <button class="sq" class:can={can[i]} class:last={s.last === i} disabled={!can[i]} aria-label={label(i)} style:--mine="var(--p{Math.max(me, 0)})" onclick={() => play(i)}>
        {#key who}{#if who !== -1}<span class:turned={s.flipped.includes(i)} class:new={s.last === i} style:--c="var(--p{who})" style:--was="var(--p{1 - who})"></span>{/if}{/key}
      </button>
    {/each}
  </div>
  <p>{#if s.passed && !over}{names[other]} couldn't move, so {names[1 - other] === "You" ? "you go" : `${names[1 - other]} goes`} again{/if}</p>
</div>

<style>
  .table { --size: min(100cqw, 100cqh - 32px, 760px); display: grid; justify-items: center; gap: 6px; }
  p { margin: 0; min-height: 22px; color: var(--warn); font-weight: 600; text-align: center; }
  .board { width: var(--size); height: var(--size); display: grid; grid-template-columns: repeat(8, 1fr); grid-template-rows: repeat(8, 1fr); gap: 2px; padding: 5px; border-radius: 12px; background: #16382f; }
  .sq { position: relative; min-width: 0; min-height: 0; padding: 0; border: 0; border-radius: 4px; background: #236150; touch-action: manipulation; }
  .sq:disabled { cursor: default; }
  .sq.last { background: #358a72; }
  .sq.can::after { content: ""; position: absolute; inset: 36%; border-radius: 50%; background: var(--mine); }
  @media (hover: hover) { .sq.can:hover::after { inset: 9%; opacity: 0.55; } }
  span { position: absolute; inset: 9%; border-radius: 50%; background: var(--c); box-shadow: 0 0.5cqmin 0 rgba(0, 0, 0, 0.35), inset 0 0 0 0.7cqmin rgba(255, 255, 255, 0.16); }
  .new { animation: pop 180ms ease-out; }
  .turned { animation: turn 420ms ease-in-out; }
  @keyframes pop { from { transform: scale(0.4); } }
  @keyframes turn { from { background: var(--was); transform: rotateY(180deg); } 49% { background: var(--was); } 51% { background: var(--c); } }
</style>
