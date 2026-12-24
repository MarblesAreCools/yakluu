<script lang="ts">
  import type { BoardProps } from "../board";
  import type { Dots, DotsMove } from "../rules/dots";

  let { s, me, names, turn, play }: BoardProps<Dots, DotsMove> = $props();
  let at = $state(-1);
  const flat = $derived(s.size * (s.size + 1));
  /** Room around the dots, in boxes. */
  const EDGE = 0.22;
  const whole = $derived(s.size + EDGE * 2);
  const dots = $derived(Array.from({ length: (s.size + 1) ** 2 }, (_, i) => [i % (s.size + 1), Math.floor(i / (s.size + 1))]));
  /** Where a line begins, and whether it stands. */
  const line = (i: number) => (i < flat ? { x: i % s.size, y: Math.floor(i / s.size), up: false } : { x: (i - flat) % (s.size + 1), y: Math.floor((i - flat) / (s.size + 1)), up: true });
  const path = (i: number) => {
    const { x, y, up } = line(i);
    return `M${x} ${y}${up ? "v" : "h"}1`;
  };
  const label = (i: number) => {
    const { x, y, up } = line(i);
    return `${up ? "Standing" : "Flat"} line, row ${y + 1}, column ${x + 1}${s.lines[i] === -1 ? "" : `, ${names[s.lines[i]]}`}`;
  };
  const pct = (n: number) => `${(n / whole) * 100}%`;
</script>

<div class="board" role="group" aria-label="Board">
  <svg viewBox="{-EDGE} {-EDGE} {whole} {whole}" aria-hidden="true">
    {#each s.boxes as who, i (i)}
      {#if who !== -1}
        <g class="box" style:--c="var(--p{who})">
          <rect x={(i % s.size) + 0.06} y={Math.floor(i / s.size) + 0.06} width="0.88" height="0.88" rx="0.1" />
          <text x={(i % s.size) + 0.5} y={Math.floor(i / s.size) + 0.5} dy="0.125">{[...names[who]][0]}</text>
        </g>
      {/if}
    {/each}
    {#each s.lines as who, i (i)}
      <path d={path(i)} class:drawn={who !== -1} class:at={at === i && who === -1 && turn} class:last={s.last === i} style:--c="var(--p{who === -1 ? Math.max(me, 0) : who})" />
    {/each}
    {#if s.last !== -1}<path d={path(s.last)} class="core" />{/if}
    {#each dots as [x, y] (`${x},${y}`)}<circle cx={x} cy={y} r="0.095" />{/each}
  </svg>
  {#each s.lines as who, i (i)}
    {@const { x, y, up } = line(i)}
    <!-- Diamonds: each spot on the board belongs to the line nearest to it. -->
    <button style:left={pct(x + EDGE - (up ? 0.5 : 0))} style:top={pct(y + EDGE - (up ? 0 : 0.5))} style:width={pct(1)} style:height={pct(1)} disabled={!turn || who !== -1} aria-label={label(i)}
      onclick={() => play(i)} onpointerenter={() => (at = i)} onpointerleave={() => (at = -1)} onfocus={() => (at = i)} onblur={() => (at = -1)}></button>
  {/each}
</div>

<style>
  .board { position: relative; overflow: clip; border-radius: 14px; width: min(100cqw, 100cqh - 4px, 680px); aspect-ratio: 1; }
  svg { display: block; width: 100%; height: 100%; background: var(--panel); }
  path { fill: none; stroke: #2b303d; stroke-width: 0.07; stroke-linecap: round; }
  path.at { stroke: color-mix(in srgb, var(--c) 65%, transparent); stroke-width: 0.13; }
  path.drawn { stroke: var(--c); stroke-width: 0.13; }
  path.last { stroke-width: 0.17; stroke-dasharray: 1; animation: draw 220ms ease-out; }
  path.core { stroke: #fff; stroke-width: 0.045; }
  circle { fill: #dfe4f2; }
  rect { fill: color-mix(in srgb, var(--c) 34%, var(--panel)); }
  text { font: 700 0.36px system-ui, sans-serif; text-anchor: middle; fill: var(--c); }
  .box { transform-box: fill-box; transform-origin: center; animation: pop 260ms cubic-bezier(0.3, 1.6, 0.6, 1); }
  button { position: absolute; padding: 0; border: 0; background: none; clip-path: polygon(50% 0, 100% 50%, 50% 100%, 0 50%); touch-action: manipulation; }
  button:disabled { cursor: default; }
  @keyframes draw { from { stroke-dashoffset: 1; } }
  @keyframes pop { from { transform: scale(0.4); opacity: 0; } }
</style>
