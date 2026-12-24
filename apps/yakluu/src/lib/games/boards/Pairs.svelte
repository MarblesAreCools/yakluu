<script lang="ts" module>
  // Drawn on 48 by 48: a name, then shapes and their colors, from back to front.
  const o = (x: number, y: number, r: number) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0z`;
  const SYMBOLS: [string, ...[string, string][]][] = [
    ["sun", ["M24 3l4.5 8 8.5-3-1 9 9 2.5-6 6.5 6 6.5-9 1 1 9-8.5-2.5L24 47l-4.5-7L11 42.5l1-9-9-1L9 26l-6-6.5L12 17l-1-9 8.5 3z", "#ff9f45"], [o(24, 25, 10.5), "#ffd84d"]],
    ["moon", ["M31 5a20 20 0 1 0 12 28A17 17 0 0 1 31 5z", "#c9b8ff"], [o(17, 24, 2.5), "#a68df0"], [o(24, 34, 3.2), "#a68df0"]],
    ["heart", ["M24 43S5 31 5 17.5A10.3 10.3 0 0 1 24 12a10.3 10.3 0 0 1 19 5.5C43 31 24 43 24 43z", "#ff5d73"]],
    ["star", ["M24 3l6.5 13.5L45 18.5 34.5 29 37 44 24 37 11 44l2.5-15L3 18.5l14.5-2z", "#ffd23f"]],
    ["tree", ["M21 34h6v11h-6z", "#a4683c"], ["M24 3l12 15h-6l9 11h-7l8 9H8l8-9H9l9-11h-6z", "#37b26c"]],
    ["flower", [[[24, 11], [36.4, 20], [31.6, 34.5], [16.4, 34.5], [11.6, 20]].map(([x, y]) => o(x, y, 8.2)).join(""), "#ff8fc8"], [o(24, 24.5, 6.5), "#ffe066"]],
    ["fish", ["M32 24l12-10v20z", "#1d9bb8"], ["M4 24c5-9 12-12 18-12s12 5 15 12c-3 7-9 12-15 12S9 33 4 24z", "#3cc8dd"], [o(14, 21, 2.3), "#0d3b47"]],
    ["apple", ["M24 15c-4-4-17-3-17 11 0 10 7 18 12 18 2 0 3-1 5-1s3 1 5 1c5 0 12-8 12-18 0-14-13-15-17-11z", "#e5484d"], ["M22.5 15c0-5-1-8-3-11h3.5c1.5 3 2.3 6 2.3 11z", "#7b4a2a"], ["M27 10c1-5 6-7 11-6-1 5-6 8-11 6z", "#5ccc6c"]],
    ["house", ["M9 22h30v21H9z", "#f1e3c8"], ["M24 4L3 23h42z", "#d9534f"], ["M19.5 43V30h9v13z", "#7b5a43"]],
    ["umbrella", ["M22.5 22h3v16a5 5 0 0 1-10.5 0h3a2 2 0 0 0 4.5 0z", "#d0d5e2"], ["M24 4v3C13 7 4 15 4 26c3-3 7-3 10 0 3-3 7-3 10 0 3-3 7-3 10 0 3-3 7-3 10 0C44 15 35 7 24 7z", "#8f6bff"]],
    ["mushroom", ["M17 24h14c-1 7 1 11 2 15 1 5-19 5-18 0 1-4 3-8 2-15z", "#f3ead9"], ["M4 26C4 13 13 5 24 5s20 8 20 21c0 3-40 3-40 0z", "#e0453a"], [`${o(16, 16, 3.5)}${o(30, 13, 3)}${o(35, 21, 2.5)}${o(25, 21, 2.2)}`, "#fff"]],
    ["boat", ["M4 32h40l-6 11H11z", "#b4683a"], ["M25 4l15 24H25z", "#f4f6fb"], ["M22 10L8 28h14z", "#5b8cff"]],
    ["balloon", ["M23 34h2l-1.5 13h-1z", "#d0d5e2"], ["M24 2c9 0 14.5 6.5 14.5 14.5C38.5 25 31 34 24 34S9.5 25 9.5 16.5C9.5 8.5 15 2 24 2z", "#2fd0b5"], ["M21 37l3-4 3 4z", "#1ea48e"]],
    ["bell", [o(24, 40, 4.5), "#b97a10"], ["M24 4a3 3 0 0 1 3 3c7 1 10 7 10 14 0 9 2 12 6 16H5c4-4 6-7 6-16 0-7 3-13 10-14a3 3 0 0 1 3-3z", "#f0a92e"]],
    ["gem", ["M12 7h24l9 12-21 25L3 19z", "#38b6ff"], ["M3 19h42L24 44z", "#1c8fe0"], ["M16 19h16l-8 25zM24 7l8 12H16z", "#9ee0ff"]],
    ["ice cream", ["M13 24h22L24 47z", "#d99a55"], [o(24, 16, 12.5), "#ffb3d1"], ["M10 21h28a3.5 3.5 0 0 1-6 3 4.5 4.5 0 0 1-8 1 4.5 4.5 0 0 1-8-1 3.5 3.5 0 0 1-6-3z", "#ff8ab8"]],
    ["cherries", ["M33 5c-9 3-17 11-20 24l3 1C19 19 25 11 31 8c-2 7-1 15 1 22l3-1c-3-8-3-16 0-23z", "#4b9b3f"], [`${o(13.5, 35, 9)}`, "#d2264b"], [`${o(34, 36, 9)}`, "#ee3a5f"]],
    ["lightning", ["M29 2L8 27h13l-4 19 23-27H26z", "#e9f04a"]],
  ];
</script>

<script lang="ts">
  import type { BoardProps } from "../board";
  import type { Pairs, PairsMove } from "../rules/pairs";

  let { s, names, turn, play }: BoardProps<Pairs, PairsMove> = $props();
  const open = (i: number) => s.open.includes(i);
  const label = (i: number) => {
    const what = open(i) || s.taken[i] !== -1 ? SYMBOLS[s.cards[i]][0] : "face down";
    return `Card ${i + 1}, ${what}${s.taken[i] === -1 ? "" : `, ${names[s.taken[i]]}`}`;
  };
</script>

<div class="board n{s.cards.length}" role="group" aria-label="Cards">
  {#each s.cards as symbol, i (i)}
    {@const has = s.taken[i]}
    <button class="card" class:open={open(i)} class:gone={has !== -1 && !open(i)} class:pair={has !== -1 && open(i)} style:--c="var(--p{Math.max(has, 0)})"
      disabled={!turn || has !== -1 || (s.open.length === 1 && open(i))} aria-label={label(i)} onclick={() => play(i)}>
      {#if open(i) || has !== -1}
        <span class="face"><svg viewBox="0 0 48 48" aria-hidden="true">{#each SYMBOLS[symbol].slice(1) as [d, fill], k (k)}<path {d} {fill} />{/each}</svg></span>
      {:else}<span class="back"></span>{/if}
    </button>
  {/each}
</div>

<style>
  .board { --cols: 6; --rows: 4; display: grid; grid-template-columns: repeat(var(--cols), 1fr); gap: clamp(5px, 1.4cqmin, 10px); width: min(100cqw, (100cqh - 4px) * var(--cols) / var(--rows), 900px); }
  .n16 { --cols: 4; }
  .n36 { --cols: 9; }
  .card { aspect-ratio: 1; min-width: 0; padding: 0; border: 0; background: none; perspective: 400px; touch-action: manipulation; }
  .card:disabled { cursor: default; }
  .card > span { display: grid; place-items: center; width: 100%; height: 100%; border-radius: 14%; border: 2px solid transparent; }
  .back { background: repeating-linear-gradient(45deg, #3a4a86 0 7px, #34437b 7px 14px); border-color: #5b70bd !important; }
  @media (hover: hover) { .card:not(:disabled):hover .back { filter: brightness(1.25); } }
  .face { background: #f3f5fb; animation: flip 260ms ease-out; }
  .open .face { border-color: #fff; }
  .pair .face { border-color: var(--c); box-shadow: 0 0 0 3px var(--c); }
  .gone .face { background: none; border-color: color-mix(in srgb, var(--c) 55%, transparent); animation: none; }
  .gone svg { opacity: 0.28; }
  svg { width: 74%; }
  @keyframes flip { from { transform: rotateY(90deg); } }
  @container (max-aspect-ratio: 1 / 1) {
    .n24 { --cols: 4; --rows: 6; }
    .n36 { --cols: 6; --rows: 6; }
  }
</style>
