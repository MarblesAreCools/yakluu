<script lang="ts">
  import type { BoardProps } from "../board";
  import { ahead, type Best, type BestMove } from "../rules/best";
  import { begin, SIDE, slide, stuck, type Run, type Way } from "../rules/merge";
  import Race from "./Race.svelte";

  let { s, me, names, start, over, play, keep }: BoardProps<Best, BestMove> = $props();
  const TIME = 120_000;
  const WAYS = ["Left", "Up", "Right", "Down"];
  const ARROWS = ["ArrowLeft", "ArrowUp", "ArrowRight", "ArrowDown"];
  const SWIPE = 24;

  // Closing the game doesn't stop the clock.
  // svelte-ignore state_referenced_locally
  let run = $state.raw<Run>(keep.get("run") ?? begin(start.seed));
  // svelte-ignore state_referenced_locally
  let began = $state(keep.get<number>("began") ?? 0);
  let now = $state(Date.now());
  const left = $derived(began ? Math.min(TIME, Math.max(0, began + TIME - now)) : TIME);
  const result = $derived<BestMove | null>(!left || stuck(run) ? { score: run.score } : null);
  const playing = $derived(me >= 0 && !s.done[me] && !result);
  /** By number, so that none changes places in the page while it slides. */
  const tiles = $derived([...run.gone.map((t) => ({ ...t, gone: true })), ...run.tiles.map((t) => ({ ...t, gone: false }))].sort((a, b) => a.id - b.id));
  const cells = $derived(Array.from({ length: SIDE * SIDE }, (_, i) => run.tiles.find((t) => t.at === i)?.v ?? 0));

  $effect(() => {
    if (!began || !playing) return;
    const t = setInterval(() => (now = Date.now()), 200);
    return () => clearInterval(t);
  });

  function go(way: Way) {
    now = Date.now();
    if (!playing) return;
    const next = slide(run, way, start.seed);
    if (!next) return;
    if (!began) keep.set("began", (began = now));
    run = next;
    keep.set("run", run);
  }
  function key(e: KeyboardEvent) {
    const way = ARROWS.indexOf(e.key);
    if (way === -1 || !playing || e.ctrlKey || e.metaKey || e.altKey || (e.target as HTMLElement).closest?.("input, textarea, [contenteditable]")) return;
    e.preventDefault();
    go(way as Way);
  }

  let from: { x: number; y: number } | null = null;
  function drag(e: PointerEvent) {
    if (!from) return;
    const [x, y] = [e.clientX - from.x, e.clientY - from.y];
    if (Math.max(Math.abs(x), Math.abs(y)) < SWIPE) return;
    // One slide for each swipe.
    from = null;
    go(Math.abs(x) > Math.abs(y) ? (x < 0 ? 0 : 2) : y < 0 ? 1 : 3);
  }
</script>

<svelte:window onkeydown={key} onpointermove={drag} onpointerup={() => (from = null)} onpointercancel={() => (from = null)} />

{#if !playing}
  <Race {s} {me} {names} {over} {play} {result} />
{:else}
  <div class="all">
    <div class="side">
      <div class="clock" class:low={left < 15_000}>
        <b>{Math.floor(Math.ceil(left / 1000) / 60)}:{String(Math.ceil(left / 1000) % 60).padStart(2, "0")}</b>
        <span class="bar"><i style:width="{(left / TIME) * 100}%"></i></span>
      </div>
      <div class="score"><b>{run.score}</b> points</div>
      <p>{began ? "" : ahead(s, names) || "Join equal tiles. The clock starts with your first slide."}</p>
      <div class="ways" role="group" aria-label="Slide">
        {#each WAYS as name, way (name)}
          <button aria-label={name} onclick={() => go(way as Way)}><svg viewBox="0 0 24 24" style:rotate="{way * 90}deg" aria-hidden="true"><path d="M19 12H6M11 6l-6 6l6 6" /></svg></button>
        {/each}
      </div>
    </div>
    <div class="grid" role="img" aria-label={[0, 1, 2, 3].map((r) => `Row ${r + 1}: ${cells.slice(r * SIDE, r * SIDE + SIDE).map((v) => v || "empty").join(", ")}`).join(". ")}
      onpointerdown={(e) => (from = { x: e.clientX, y: e.clientY })}>
      {#each cells as _, i (i)}<span class="hole" style:--x={i % SIDE} style:--y={Math.floor(i / SIDE)}></span>{/each}
      {#each tiles as t (t.id)}
        <span class="tile" class:gone={t.gone} style:--x={t.at % SIDE} style:--y={Math.floor(t.at / SIDE)}>
          {#key t.v}<b class="v{Math.min(12, Math.log2(t.v))}" class:long={t.v > 999}>{t.v}</b>{/key}
        </span>
      {/each}
    </div>
  </div>
{/if}

<style>
  .all { display: flex; align-items: center; justify-content: center; gap: 28px; }
  .side { display: flex; flex-direction: column; gap: 12px; width: 230px; }
  .clock b { font-size: 34px; line-height: 1; font-variant-numeric: tabular-nums; }
  .low b { color: var(--bad); }
  .bar { display: block; height: 6px; border-radius: 3px; background: var(--panel2); margin-top: 8px; overflow: hidden; }
  .bar i { display: block; height: 100%; background: var(--ok); border-radius: 3px; transition: width 200ms linear; }
  .low .bar i { background: var(--bad); }
  .score { color: var(--muted); }
  .score b { font-size: 22px; color: var(--text); font-variant-numeric: tabular-nums; }
  p { margin: 0; font-size: 13px; color: var(--muted); }
  .ways { display: flex; gap: 8px; }
  .ways button { flex: 1; display: grid; place-items: center; height: 44px; background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; touch-action: manipulation; }
  .ways button:hover { background: var(--hover); }
  .ways svg { width: 22px; fill: none; stroke: currentColor; stroke-width: 2.4; stroke-linecap: round; stroke-linejoin: round; }
  .grid { position: relative; width: min(100cqw - 16px, 100cqh - 16px, 460px); aspect-ratio: 1; border-radius: 16px; background: var(--panel); touch-action: none; user-select: none; -webkit-user-select: none; cursor: grab; container-type: size; }
  .hole, .tile { position: absolute; width: 25%; height: 25%; padding: 1.3%; transform: translate(calc(var(--x) * 100%), calc(var(--y) * 100%)); }
  .hole::before { content: ""; display: block; height: 100%; border-radius: 12px; background: var(--bg); opacity: 0.6; }
  .tile { transition: transform 110ms ease-out; z-index: 1; }
  .tile.gone { z-index: 0; }
  .tile b { display: grid; place-items: center; height: 100%; border-radius: 12px; font-size: 9.5cqw; color: #14171f; animation: pop 200ms ease; }
  .tile b.long { font-size: 7.4cqw; }
  .tile .v1 { background: #3d4a63; color: #e9ebf1; } .tile .v2 { background: #3f6d86; color: #fff; } .tile .v3 { background: #35a3a0; } .tile .v4 { background: #45c486; } .tile .v5 { background: #9bd152; } .tile .v6 { background: #e8d04a; }
  .tile .v7 { background: #f7ae45; } .tile .v8 { background: #ff8a5c; } .tile .v9 { background: #ff6f91; } .tile .v10 { background: #d47bff; } .tile .v11 { background: #9f8bff; } .tile .v12 { background: #fff; }
  @keyframes pop { 0% { scale: 0.7; opacity: 0.4; } 70% { scale: 1.08; opacity: 1; } }
  @container (max-width: 640px) {
    .all { flex-direction: column; gap: 10px; }
    .side { display: grid; grid-template-columns: 1fr auto; align-items: end; gap: 6px 14px; width: min(100cqw - 16px, 100cqh - 150px); }
    .side p { grid-column: 1 / -1; min-height: 1.45em; }
    .ways { grid-column: 1 / -1; }
    .grid { width: min(100cqw - 16px, 100cqh - 150px); }
  }
</style>
