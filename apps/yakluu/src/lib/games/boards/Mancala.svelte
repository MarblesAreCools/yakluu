<script lang="ts">
  import type { BoardProps } from "../board";
  import type { Mancala, MancalaMove } from "../rules/mancala";

  let { s, me, names, turn, play }: BoardProps<Mancala, MancalaMove> = $props();
  /** My first pit: mine are always at the bottom, and stones go around to the right. */
  const base = $derived(me === 1 ? 7 : 0);
  const near = $derived([0, 1, 2, 3, 4, 5].map((i) => base + i));
  const far = $derived([12, 11, 10, 9, 8, 7].map((i) => (base + i) % 14));
  const COLORS = ["#ffcf5c", "#7fd8be", "#ff8d7a", "#9db7ff", "#e6a3ff"];

  const seatOf = (pit: number) => (pit < 7 ? 0 : 1);
  const who = $derived(s.from === -1 ? -1 : seatOf(s.from));
  const prizeIn = $derived(s.took.length ? who * 7 + 6 : -1);
  /** The stones in a pit; the ones that just came are the last. */
  function stones(pit: number) {
    const n = s.pits[pit];
    const came = s.sown.flatMap((p, k) => (p === pit ? [k] : []));
    if (pit === prizeIn) came.push(...Array(s.prize).fill(s.sown.length));
    return Array.from({ length: n }, (_, j) => {
      const r = Math.sqrt((j + 0.5) / Math.max(n, 9));
      return { x: 50 + 36 * r * Math.cos(j * 2.4), y: 50 + 38 * r * Math.sin(j * 2.4), color: COLORS[(j + pit) % 5], when: came[j - (n - came.length)] ?? -1 };
    });
  }
  const count = (n: number) => `${n} ${n === 1 ? "stone" : "stones"}`;
  const note = $derived.by(() => {
    if (s.from === -1) return turn ? "Pick a pit: its stones go one by one to the right" : "";
    const lost = s.rest.findIndex((n) => n > 0);
    if (lost !== -1) return `The last ${count(s.rest[lost])} ${s.rest[lost] === 1 ? "goes" : "go"} to ${names[lost] === "You" ? "you" : names[lost]}`;
    if (s.took.length) return `${names[who]} took ${count(s.prize)}`;
    if (!s.rest.length && s.next === who) return `The last one was for the store: ${names[who] === "You" ? "you go" : `${names[who]} goes`} again`;
    return "";
  });
</script>

{#snippet heap(pit: number)}
  <span class="hole" class:from={s.from === pit} class:took={s.took.includes(pit)}>
    {#key s}
      {#each stones(pit) as t, j (j)}<i class:new={t.when >= 0} style:left="{t.x}%" style:top="{t.y}%" style:background={t.color} style:--wait="{Math.max(t.when, 0) * 90}ms"></i>{/each}
    {/key}
  </span>
{/snippet}

{#snippet store(pit: number)}
  <div class="store" style:--c="var(--p{seatOf(pit)})" role="img" aria-label="{names[seatOf(pit)]}, store: {count(s.pits[pit])}">
    <b>{s.pits[pit]}</b>{@render heap(pit)}
  </div>
{/snippet}

<div class="table">
  <div class="board" role="group" aria-label="Board">
    {@render store((base + 13) % 14)}
    <div class="pits">
      {#each [...far, ...near] as pit, i (pit)}
        {@const mine = turn && seatOf(pit) === me}
        <button class="pit" class:near={i > 5} class:mine={mine && s.pits[pit] > 0} style:--c="var(--p{seatOf(pit)})" disabled={!mine || !s.pits[pit]}
          aria-label="{names[seatOf(pit)]}, pit {(pit % 7) + 1}: {count(s.pits[pit])}" onclick={() => play(pit % 7)}>
          <b>{s.pits[pit]}</b>{@render heap(pit)}
        </button>
      {/each}
    </div>
    {@render store(base + 6)}
  </div>
  <p>{note}</p>
</div>

<style>
  .table { display: grid; justify-items: center; gap: 10px; }
  p { margin: 0; min-height: 22px; color: var(--muted); text-align: center; }
  .board { --w: min(100cqw, 230cqh - 80px, 940px); width: var(--w); height: calc(var(--w) * 0.42); display: grid; grid-template-columns: 1.15fr 6fr 1.15fr; gap: 1.2%; padding: 1.5%; border-radius: 28px; background: linear-gradient(#6b4a33, #57392a); }
  .pits { display: grid; grid-template-columns: repeat(6, 1fr); grid-template-rows: 1fr 1fr; gap: 4% 1.5%; min-width: 0; min-height: 0; }
  .store, .pit { min-width: 0; min-height: 0; display: flex; flex-direction: column; align-items: stretch; gap: 3px; padding: 0; border: 0; background: none; color: #f3e6d6; touch-action: manipulation; }
  .pit.near { flex-direction: column-reverse; }
  .pit:disabled { cursor: default; }
  b { text-align: center; font-size: clamp(13px, 3cqmin, 17px); line-height: 1.25; font-variant-numeric: tabular-nums; }
  .store b { font-size: clamp(17px, 5cqmin, 26px); }
  .hole { position: relative; flex: 1; min-height: 0; border-radius: 999px; background: #33201a; box-shadow: inset 0 3px 8px rgba(0, 0, 0, 0.5); border: 2px solid transparent; }
  .store .hole { border-color: var(--c); }
  .pit.mine .hole { border-color: var(--c); background: #40291f; }
  @media (hover: hover) { .pit.mine:hover .hole { background: #573a2c; } }
  .hole.from, .hole.took { border: 2px dashed #ffffff80; }
  i { position: absolute; width: clamp(12px, 30%, 24px); aspect-ratio: 1; translate: -50% -50%; border-radius: 50%; box-shadow: inset -1px -2px 3px rgba(0, 0, 0, 0.35), 0 1px 2px rgba(0, 0, 0, 0.5); }
  i.new { outline: 2px solid #fff; animation: fall 240ms ease-out var(--wait) backwards; }
  @keyframes fall { from { transform: translateY(-160%) scale(1.3); opacity: 0; } }
  @container (max-aspect-ratio: 1 / 1) { .board { --w: min(100cqw, 640px); height: min(var(--w) * 0.92, 100cqh - 60px); border-radius: 20px; } }
</style>
