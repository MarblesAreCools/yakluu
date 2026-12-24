<script lang="ts">
  import type { BoardProps } from "../board";
  import { ahead, type Best, type BestMove } from "../rules/best";
  import { begin, cleared, field, flag, near, open, type Dig } from "../rules/mines";
  import Race from "./Race.svelte";

  let { s, me, names, start, over, play, keep }: BoardProps<Best, BestMove> = $props();
  /** Seconds for each mine hit. */
  const COST = 10;
  const LONG = 380;

  // svelte-ignore state_referenced_locally
  const f = field(start.seed, start.opt.level);
  const numbers = f.mines.map((_, i) => near(f, i));
  const mines = f.mines.filter(Boolean).length;
  // Closing the game doesn't stop the clock.
  // svelte-ignore state_referenced_locally
  let dig = $state.raw<Dig>(keep.get("dig") ?? begin(f));
  // svelte-ignore state_referenced_locally
  let began = $state(keep.get<number>("began") ?? 0);
  // svelte-ignore state_referenced_locally
  let result = $state.raw<BestMove | null>(keep.get("result") ?? null);
  let now = $state(Date.now());
  let flagging = $state(false);
  let zoom = $state(false);
  /** Where the arrow keys are. */
  let at = $state(f.start);
  let cells = $state<HTMLButtonElement[]>([]);

  const playing = $derived(me >= 0 && !s.done[me] && !result);
  const seconds = $derived(began ? Math.max(0, Math.floor((now - began) / 1000)) + dig.hits * COST : 0);
  const left = $derived(mines - dig.hits - dig.flags.filter(Boolean).length);
  const clock = (t: number) => `${Math.floor(t / 60)}:${String(t % 60).padStart(2, "0")}`;

  $effect(() => {
    if (!began || !playing) return;
    const t = setInterval(() => (now = Date.now()), 250);
    return () => clearInterval(t);
  });

  function change(next: Dig | null) {
    if (!next || !playing) return;
    now = Date.now();
    if (!began) keep.set("began", (began = now));
    dig = next;
    keep.set("dig", dig);
    if (cleared(f, dig)) keep.set("result", (result = { score: -seconds, note: clock(seconds) }));
  }
  const mark = (i: number) => began && change(flag(dig, i));
  function tap(i: number) {
    at = i;
    if (flagging && !dig.open[i]) mark(i);
    else change(open(f, dig, i));
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  let mouse = false;
  /** This press put a flag: the click after it does nothing. */
  let held = false;
  $effect(() => () => clearTimeout(timer));
  function press(e: PointerEvent, i: number) {
    clearTimeout(timer);
    held = false;
    mouse = e.pointerType === "mouse";
    if (e.button) return;
    timer = setTimeout(() => {
      held = true;
      mark(i);
    }, LONG);
  }
  const release = () => clearTimeout(timer);
  function menu(e: MouseEvent, i: number) {
    e.preventDefault();
    clearTimeout(timer);
    // On a touch screen, this is the long press again.
    if (mouse && !held) mark(i);
  }
  function key(e: KeyboardEvent, i: number) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    if (e.key === "f" || e.key === "F") return void mark(i);
    const x = i % f.w;
    const to = { ArrowLeft: x ? i - 1 : i, ArrowRight: x < f.w - 1 ? i + 1 : i, ArrowUp: i - f.w, ArrowDown: i + f.w }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    if (!cells[to]) return;
    at = to;
    cells[to].focus();
  }
  function says(i: number): string {
    const what = dig.open[i] ? (f.mines[i] ? "mine" : numbers[i] ? `${numbers[i]} around` : "empty") : dig.flags[i] ? "flag" : !began && i === f.start ? "start here" : "hidden";
    return `Row ${Math.floor(i / f.w) + 1}, column ${(i % f.w) + 1}, ${what}`;
  }
</script>

{#if !playing}
  <Race {s} {me} {names} {over} {play} {result} />
{:else}
  <div class="all" class:zoom style:--w={f.w} style:--h={f.h}>
    <div class="bar">
      <span class="time" aria-label="Time">{clock(seconds)}</span>
      <span class="left" aria-label="Mines left"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 21V4L18 8.5L7 13" /></svg>{left}</span>
      {#if f.w > 9}<button class="btn big" aria-pressed={zoom} onclick={() => (zoom = !zoom)}>Zoom</button>{/if}
      <button class="btn" class:primary={flagging} aria-pressed={flagging} onclick={() => (flagging = !flagging)}>Flag</button>
      {#if dig.hits}<span class="hits">{dig.hits} × +{COST} s</span>{/if}
    </div>
    <div class="scroll">
      <div class="ground" role="group" aria-label="Field">
        {#each f.mines as mine, i (i)}
          {@const up = dig.open[i]}
          <button bind:this={cells[i]} class="n{up && !mine ? numbers[i] : 0}" class:up class:hit={up && mine} class:odd={((i % f.w) + Math.floor(i / f.w)) % 2} tabindex={i === at ? 0 : -1} disabled={!began && i !== f.start} aria-label={says(i)}
            onclick={(e) => !(held && e.detail) && tap(i)} onpointerdown={(e) => press(e, i)} onpointerup={release} onpointerleave={release} onpointercancel={release} oncontextmenu={(e) => menu(e, i)} onkeydown={(e) => key(e, i)}>
            {#if up && mine}<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="6" /><path d="M12 2.5v19M2.5 12h19M5.3 5.3l13.4 13.4M18.7 5.3L5.3 18.7" /></svg>
            {:else if up}{numbers[i] || ""}
            {:else if dig.flags[i]}<svg class="flag" viewBox="0 0 24 24" aria-hidden="true"><path d="M7 21V4L18 8.5L7 13" /></svg>
            {:else if !began && i === f.start}<span class="star">★</span>{/if}
          </button>
        {/each}
      </div>
    </div>
    <p class:off={began}>{ahead(s, names) || "Tap the star to begin."} Hold a square, or use Flag, to mark a mine. A mine costs {COST} seconds.</p>
  </div>
{/if}

<style>
  .all { display: grid; grid-template: "bar ground" auto "text ground" auto / 170px auto; align-content: center; justify-content: center; gap: 14px 24px; max-width: 100cqw; --cell: min((100cqh - 8px) / var(--h), (100cqw - 220px) / var(--w), 46px); }
  .bar { grid-area: bar; align-self: end; display: grid; grid-template-columns: auto auto; align-items: center; gap: 12px; }
  .time { font-size: 32px; font-weight: 700; font-variant-numeric: tabular-nums; }
  .left { display: flex; align-items: center; justify-content: flex-end; gap: 4px; font-size: 18px; font-weight: 600; }
  svg { fill: none; stroke: currentColor; stroke-width: 2.2; stroke-linecap: round; stroke-linejoin: round; }
  .left svg { width: 20px; color: var(--warn); fill: var(--warn); }
  .bar .btn { grid-column: 1 / -1; }
  .hits { grid-column: 1 / -1; color: var(--bad); font-weight: 600; font-size: 13px; }
  p { grid-area: text; margin: 0; font-size: 13px; color: var(--muted); }
  /* Keeps its place, so that nothing moves under a finger. */
  .off { visibility: hidden; }
  .bar .big { display: none; }
  .scroll { grid-area: ground; max-width: 100%; border-radius: 10px; overflow: hidden; }
  .ground { display: grid; grid-template-columns: repeat(var(--w), var(--cell)); grid-auto-rows: var(--cell); }
  .ground button { display: grid; place-items: center; padding: 0; border: 0; background: #4a5b8c; font-size: calc(var(--cell) * 0.62); font-weight: 800; line-height: 1; touch-action: manipulation; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; }
  .ground .odd { background: #435383; }
  .ground button:not(.up):not(:disabled):hover { background: #5b6ea6; }
  .ground button:not(.up):active { background: #7488c4; }
  .ground button:disabled { cursor: default; opacity: 0.8; }
  .ground .up { background: #1d212b; animation: dig 160ms ease; cursor: default; }
  .ground .up.odd { background: #20252f; }
  .ground .hit, .ground .hit.odd { background: var(--bad); color: #2a1010; }
  .ground button:focus-visible { outline-offset: -2px; }
  .ground svg { width: 74%; }
  .hit circle { fill: currentColor; }
  .flag { color: var(--warn); fill: var(--warn); animation: plant 200ms ease; }
  .star { color: #fff; animation: beat 0.7s ease infinite alternate; }
  .n1 { color: #86a2ff; } .n2 { color: #4fd196; } .n3 { color: #ff8478; } .n4 { color: #c79bff; } .n5 { color: #f5c451; } .n6 { color: #4fd0e0; } .n7 { color: #ff8fc8; } .n8 { color: #fff; }
  @keyframes dig { from { opacity: 0.3; } }
  @keyframes plant { from { transform: translateY(-60%); opacity: 0; } }
  @keyframes beat { to { scale: 1.35; } }
  @container (max-width: 640px) {
    .all { grid-template: "bar" auto "ground" auto "text" auto / minmax(0, auto); justify-items: center; gap: 8px; --cell: min(100cqw / var(--w), (100cqh - 100px) / var(--h)); }
    .bar { display: flex; flex-wrap: wrap; width: 100%; gap: 6px 12px; min-height: 40px; }
    .bar .big { display: inline-flex; }
    .bar .btn { min-height: 38px; }
    .time { font-size: 24px; min-width: 58px; }
    .left { flex: 1; justify-content: flex-start; }
    p { font-size: 12px; text-align: center; min-height: 2.9em; }
    .zoom p { display: none; }
    .zoom { --cell: 38px; }
    .zoom .scroll { overflow: auto; max-height: calc(100cqh - 50px); }
  }
</style>
