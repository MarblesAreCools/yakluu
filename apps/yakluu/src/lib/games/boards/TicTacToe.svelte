<script lang="ts">
  import type { BoardProps } from "../board";
  import { allowed, small, type TicTacToe, type TicTacToeMove } from "../rules/tictactoe";

  let { s, me, names, turn, over, play }: BoardProps<TicTacToe, TicTacToeMove> = $props();
  const PLACES = ["top left", "top", "top right", "left", "middle", "right", "bottom left", "bottom", "bottom right"];
  const nine = $derived(s.boards.length > 0);
  /** Where whoever's turn it is has to play. */
  const open = (b: number) => !over && s.boards[b] === -1 && (s.must === -1 || s.must === b);
</script>

{#snippet mark(who: number)}
  <svg viewBox="0 0 24 24" class="mark" style:--c="var(--p{who})" aria-hidden="true">
    {#if who === 0}<path d="M6 6l12 12M18 6L6 18" />{:else}<circle cx="12" cy="12" r="6.8" />{/if}
  </svg>
{/snippet}

{#snippet cell(i: number, where: string)}
  {@const who = s.cells[i]}
  <button class="cell" class:last={s.last === i} class:won={!nine && s.line.includes(i)} disabled={!turn || !allowed(s, i)} style:--mine="var(--p{Math.max(me, 0)})"
    aria-label="{where}{who === -1 ? '' : `, ${names[who]}`}" onclick={() => play(i)}>
    {#if who !== -1}{@render mark(who)}{/if}
  </button>
{/snippet}

{#if nine}
  <div class="big" role="group" aria-label="Nine boards">
    {#each s.boards as won, b (b)}
      <div class="small" class:open={open(b)} class:done={won !== -1} class:won={s.line.includes(b)} style:--c="var(--p{won})" role="group"
        aria-label="Board {PLACES[b]}{won === 2 ? ', a draw' : won === -1 ? '' : `, won by ${names[won]}`}">
        {#each small(s, b) as _, i (i)}{@render cell(b * 9 + i, `Board ${PLACES[b]}, ${PLACES[i]}`)}{/each}
        {#if won === 0 || won === 1}<div class="over">{@render mark(won)}</div>{/if}
      </div>
    {/each}
  </div>
{:else}
  <div class="small one" role="group" aria-label="Board">
    {#each s.cells as _, i (i)}{@render cell(i, PLACES[i])}{/each}
  </div>
{/if}

<style>
  .big { display: grid; grid-template-columns: repeat(3, 1fr); grid-template-rows: repeat(3, 1fr); gap: 1.6cqmin; width: min(100cqw - 8px, 100cqh - 8px, 640px); aspect-ratio: 1; }
  .small { position: relative; display: grid; grid-template-columns: repeat(3, 1fr); grid-template-rows: repeat(3, 1fr); gap: 2px; padding: 3px; border-radius: 12px; border: 2px solid transparent; background: var(--panel); transition: border-color 160ms ease; }
  .one { width: min(100cqw - 40px, 100cqh - 24px, 420px); aspect-ratio: 1; gap: 8px; background: none; }
  .small.open { border-color: var(--accent); background: #232a40; }
  .small.done { background: color-mix(in srgb, var(--c, var(--panel2)) 20%, var(--panel)); }
  .small.won { border-color: #fff; }
  .cell { display: grid; place-items: center; min-width: 0; min-height: 0; padding: 0; border: 0; border-radius: 7px; background: var(--panel2); touch-action: manipulation; transition: background-color 120ms ease; }
  .one .cell { border-radius: 16px; }
  .open .cell { background: #323b58; }
  .done .cell { opacity: 0.3; }
  .cell:disabled { cursor: default; }
  .cell:not(:disabled):hover { background: color-mix(in srgb, var(--mine) 40%, var(--panel2)); }
  .cell.last { box-shadow: inset 0 0 0 2px rgba(255, 255, 255, 0.55); }
  .cell.won { background: #454c61; }
  .mark { width: 88%; height: 88%; fill: none; stroke: var(--c); stroke-width: 3.6; stroke-linecap: round; }
  .last .mark, .over { animation: pop 220ms cubic-bezier(0.3, 1.6, 0.6, 1); }
  .over { position: absolute; inset: 0; display: grid; place-items: center; pointer-events: none; }
  @keyframes pop { from { transform: scale(0.3); opacity: 0; } }
</style>
