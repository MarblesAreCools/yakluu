<script lang="ts">
  import { untrack } from "svelte";
  import type { BoardProps } from "../board";
  import { LEAST, MOST, near, pathOf, points, score, shared, SIDE, type Grid } from "../rules/grid";
  import { loadWords, type Words } from "../words/hunt";
  import { pressed, stay } from "../words/keys";

  let { s, me, names, start, turn, over, play, keep }: BoardProps<Grid, string[]> = $props();

  const total = $derived(([1, 2, 3].includes(Number(start.opt.minutes)) ? Number(start.opt.minutes) : 2) * 60_000);
  let words = $state.raw<Words | null>(null);
  let failed = $state(false);
  const fetchWords = () => {
    failed = false;
    loadWords(s.lang).then((w) => (words = w), () => (failed = true));
  };
  untrack(fetchWords);

  // My time runs from my Start, also while this is closed: it's kept.
  // svelte-ignore state_referenced_locally
  let began = $state(keep.get<number>("began") ?? 0);
  // svelte-ignore state_referenced_locally
  let found = $state.raw(keep.get<string[]>("found") ?? []);
  let left = $state(0);
  let sure = $state(false);
  let stuck = $state(false);
  const hunting = $derived(!over && me >= 0 && !s.lists[me] && began > 0);

  let path = $state.raw<number[]>([]);
  let typed = $state("");
  const word = $derived(path.length ? path.map((i) => s.letters[i]).join("") : typed);
  const lit = $derived(path.length ? path : (pathOf(s.letters, typed) ?? []));
  let note = $state<{ text: string; good: boolean; n: number }>({ text: "", good: true, n: 0 });

  function begin() {
    began = Date.now();
    keep.set("began", began);
  }
  $effect(() => {
    if (!hunting) return;
    const tick = () => {
      left = Math.max(0, Math.min(total, began + total - Date.now()));
      if (!left && turn && !stuck) finish();
    };
    untrack(tick);
    const t = setInterval(tick, 200);
    return () => clearInterval(t);
  });
  let sending = false;
  async function finish() {
    if (sending) return;
    sending = true;
    stuck = !(await play([...found]));
    sending = false;
  }

  const say = (text: string, good = false) => (note = { text, good, n: note.n + 1 });
  function enter() {
    const w = word;
    path = [];
    typed = "";
    if (!w || !left || !words) return;
    const W = w.toUpperCase();
    if (w.length < LEAST) say("Three letters or more");
    else if (found.includes(w)) say(`You already have ${W}`);
    else if (!pathOf(s.letters, w)) say(`${W} isn't in these letters`);
    else if (!words.has(w)) say(`${W} isn't in the word list`);
    else if (found.length < MOST) {
      found = [w, ...found];
      keep.set("found", found);
      say(`${W} +${points(w)}`, true);
    }
  }
  function erase() {
    typed = word.slice(0, -1);
    path = path.slice(0, -1);
    if (path.length) typed = "";
  }
  function keydown(e: KeyboardEvent) {
    const key = hunting ? pressed(e) : null;
    if (key === null) return;
    if (key === "Enter") enter();
    else if (key === "Backspace") erase();
    else if (/^[a-zñ]$/i.test(key)) {
      typed = (word + key.toLowerCase()).slice(0, 16);
      path = [];
    } else return;
    e.preventDefault();
  }

  // Taps add one letter after the other; dragging does a whole word.
  let box: HTMLElement | undefined = $state();
  let from = -1;
  let dragged = false;
  function down(e: PointerEvent, i: number) {
    if (e.button) return;
    from = i;
    dragged = false;
  }
  function move(e: PointerEvent) {
    if (from < 0 || !box) return;
    const r = box.getBoundingClientRect();
    const x = ((e.clientX - r.left) / r.width) * SIDE;
    const y = ((e.clientY - r.top) / r.height) * SIDE;
    // Only near a letter's middle, or going diagonally would catch the ones beside it.
    if (x < 0 || y < 0 || x >= SIDE || y >= SIDE || Math.hypot((x % 1) - 0.5, (y % 1) - 0.5) > 0.4) return;
    const i = Math.floor(y) * SIDE + Math.floor(x);
    if (!dragged) {
      if (i === from) return;
      dragged = true;
      typed = "";
      path = [from];
    }
    const at = path.indexOf(i);
    if (at >= 0) path = path.slice(0, at + 1);
    else if (near(path[path.length - 1], i)) path = [...path, i];
  }
  function up() {
    if (from >= 0 && dragged) enter();
    from = -1;
  }
  function tap(e: MouseEvent, i: number) {
    if (dragged && e.detail) return;
    typed = "";
    const at = path.indexOf(i);
    if (at >= 0 && at === path.length - 1) enter();
    else if (at >= 0) path = path.slice(0, at + 1);
    else path = path.length && near(path[path.length - 1], i) ? [...path, i] : [i];
  }

  // Afterwards.
  let shown = $state("");
  const twice = $derived(shared(s));
  const best = $derived(over ? score(s) : []);
  const longest = (a: string, b: string) => b.length - a.length || (a < b ? -1 : 1);
  const missed = $derived.by(() => {
    if (!over || !words) return [];
    const had = new Set(s.lists.flatMap((l) => l ?? []));
    return words.good.filter((w) => !had.has(w) && pathOf(s.letters, w)).sort(longest).slice(0, 10);
  });
  const mid = (i: number) => `${(i % SIDE) * 100 + 50},${Math.floor(i / SIDE) * 100 + 50}`;
  const clock = $derived(`${Math.floor(Math.ceil(left / 1000) / 60)}:${String(Math.ceil(left / 1000) % 60).padStart(2, "0")}`);
</script>

<svelte:window onkeydown={keydown} onpointermove={move} onpointerup={up} onpointercancel={() => ((from = -1), (path = []))} />

{#snippet trail(cells: number[])}
  <svg viewBox="0 0 400 400" aria-hidden="true"><polyline points={cells.map(mid).join(" ")} /></svg>
{/snippet}

{#if over}
  {@const cells = shown ? (pathOf(s.letters, shown) ?? []) : []}
  <div class="end">
    <div class="letters small" role="img" aria-label="The letters: {s.letters.join(' ')}">
      {#each s.letters as c, i (i)}<span class="cell" class:lit={cells.includes(i)}>{c}</span>{/each}
      {@render trail(cells)}
    </div>
    <div class="lists">
      {#each names as name, i (i)}
        <section>
          <h3 style:--c="var(--p{i})">{name}<span>{s.lists[i] ? `${best[i] || 0} ${best[i] === 1 ? "point" : "points"}` : "Didn't finish"}</span></h3>
          <div class="words">
            {#each [...(s.lists[i] ?? [])].sort(longest) as w (w)}
              <button class="word" class:twice={twice.has(w)} class:on={shown === w} aria-label={twice.has(w) ? `${w}, found by more than one` : `${w}, ${points(w)}`} onclick={() => (shown = w)}>{w}{#if !twice.has(w)}<b>{points(w)}</b>{/if}</button>
            {:else}<span class="none">No words</span>{/each}
          </div>
        </section>
      {/each}
      {#if missed.length}
        <section>
          <h3>Nobody found</h3>
          <div class="words">{#each missed as w (w)}<button class="word" class:on={shown === w} onclick={() => (shown = w)}>{w}<b>{points(w)}</b></button>{/each}</div>
        </section>
      {/if}
    </div>
  </div>
{:else if hunting}
  <div class="hunt">
    <div class="top">
      <span class="clock" class:soon={left < 15_000} role="timer" aria-label="Time left">{clock}</span>
      <span class="bar"><i style:width="{(left / total) * 100}%" class:soon={left < 15_000}></i></span>
      {#if stuck}<button class="btn primary" onclick={finish}>Send my words</button>
      {:else}<button class="btn ghost" class:danger={sure} disabled={!turn} onclick={() => (sure ? finish() : (sure = true))} onblur={() => (sure = false)}>{sure ? "Sure?" : "I'm done"}</button>{/if}
    </div>
    <div class="field">
      <div class="now" aria-live="polite">
        {#if word}<span class="typing" class:off={!lit.length}>{word}</span>
        {:else}{#key note.n}<span class="note" class:good={note.good}>{note.text || "Drag, tap or type"}</span>{/key}{/if}
      </div>
      <div class="letters" bind:this={box} role="group" aria-label="Letters">
        {#each s.letters as c, i (i)}
          <button class="cell" class:lit={lit.includes(i)} class:last={path[path.length - 1] === i} aria-label="{c.toUpperCase()}, row {Math.floor(i / SIDE) + 1}, column {(i % SIDE) + 1}" aria-pressed={lit.includes(i)}
            onmousedown={stay} onpointerdown={(e) => down(e, i)} onclick={(e) => tap(e, i)}>{c}</button>
        {/each}
        {@render trail(lit)}
      </div>
      <div class="do">
        <button class="btn" disabled={!word} onmousedown={stay} onclick={() => ((path = []), (typed = ""))}>Clear</button>
        <button class="btn go" disabled={word.length < LEAST} onmousedown={stay} onclick={enter}>Enter</button>
      </div>
    </div>
    <div class="mine">
      <h3>{found.length} {found.length === 1 ? "word" : "words"}<span>{found.reduce((n, w) => n + points(w), 0)} points so far</span></h3>
      <div class="words">{#each found as w (w)}<span class="word">{w}<b>{points(w)}</b></span>{/each}</div>
    </div>
  </div>
{:else}
  <div class="wait">
    {#if me >= 0 && !s.lists[me]}
      <div class="letters small hidden" aria-hidden="true">{#each s.letters as _, i (i)}<span class="cell">?</span>{/each}</div>
      <p>Make words from letters that touch, also corner to corner. Three letters or more, each square once per word.</p>
      <p class="quiet">You have {total / 60_000} {total === 60_000 ? "minute" : "minutes"} from the moment you start, even if you close the game. Words that somebody else finds too don't count.</p>
      {#if failed}<button class="btn" onclick={fetchWords}>Couldn't get the word list. Try again</button>
      {:else}<button class="btn go big" disabled={!words || !turn} onclick={begin}>Start</button>{/if}
    {:else}
      {#if me >= 0}
        <p>You found {s.lists[me]?.length} {s.lists[me]?.length === 1 ? "word" : "words"}.</p>
        <div class="words">{#each [...(s.lists[me] ?? [])].sort(longest) as w (w)}<span class="word">{w}<b>{points(w)}</b></span>{/each}</div>
      {/if}
      <p class="quiet">You'll see everybody's words when they're all done.</p>
    {/if}
  </div>
{/if}

<style>
  .letters { position: relative; display: grid; grid-template-columns: repeat(4, 1fr); width: var(--size); height: var(--size); touch-action: none; user-select: none; -webkit-user-select: none; }
  .cell { margin: 5%; padding: 0; border: 0; border-radius: 16%; background: linear-gradient(#f5efe0, #e4dac2); color: #2b2a26; display: grid; place-items: center; font-size: calc(var(--size) * 0.12); font-weight: 750; line-height: 1; text-transform: uppercase; box-shadow: 0 0.12em 0 #b3a787;
    transition: background-color 80ms ease, transform 80ms ease; }
  .cell.lit { background: var(--accent); color: #10183a; box-shadow: 0 0.12em 0 var(--accent2); }
  .cell.last { transform: scale(1.06); }
  svg { position: absolute; inset: 0; width: 100%; height: 100%; pointer-events: none; }
  polyline { fill: none; stroke: #fff; stroke-opacity: 0.4; stroke-width: 9; stroke-linecap: round; stroke-linejoin: round; }

  .hunt { width: 100%; height: 100%; display: grid; grid-template: auto auto minmax(0, 1fr) / minmax(0, 1fr); gap: 8px; --size: min(100cqw - 16px, 100cqh - 250px); }
  .top { display: flex; align-items: center; gap: 12px; }
  .clock { font-size: 22px; font-weight: 750; font-variant-numeric: tabular-nums; }
  .clock.soon { color: var(--bad); }
  .bar { flex: 1; height: 8px; border-radius: 4px; background: var(--panel2); overflow: hidden; }
  .bar i { display: block; height: 100%; border-radius: 4px; background: var(--accent); transition: width 200ms linear; }
  .bar i.soon { background: var(--bad); }
  .field { display: grid; justify-items: center; gap: 6px; }
  .now { height: 32px; display: grid; place-items: center; }
  .typing { font-size: 24px; font-weight: 750; letter-spacing: 0.08em; text-transform: uppercase; }
  .typing.off { color: var(--muted); }
  .note { color: var(--muted); font-weight: 600; animation: rise 160ms ease-out; }
  .note.good { color: var(--ok); }
  .do { display: flex; gap: 8px; width: min(100%, var(--size)); }
  .do .btn { flex: 1; }
  .mine { min-height: 0; display: grid; grid-template-rows: auto minmax(0, 1fr); gap: 6px; }
  h3 { margin: 0; font-size: 14px; display: flex; gap: 10px; align-items: baseline; }
  h3 span { color: var(--muted); font-weight: 400; font-size: 13px; }
  .words { display: flex; flex-wrap: wrap; gap: 6px; align-content: flex-start; overflow-y: auto; }
  .word { display: inline-flex; gap: 6px; align-items: baseline; background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; padding: 3px 9px; color: var(--text); }
  .word b { color: var(--ok); font-size: 12px; }
  .mine .word { animation: rise 200ms ease-out; }
  button.word { min-height: 32px; align-items: center; }
  .word.twice { text-decoration: line-through; color: var(--muted); }
  .word.on { border-color: var(--accent); }

  .end { width: 100%; max-height: 100%; display: grid; grid-template: auto minmax(0, 1fr) / minmax(0, 1fr); gap: 14px; justify-items: center; }
  .small { --size: 150px; touch-action: auto; }
  .hidden { opacity: 0.6; }
  .lists { width: 100%; overflow-y: auto; display: grid; align-content: start; gap: 16px; }
  section { display: grid; gap: 7px; }
  section h3 { justify-self: start; border-bottom: 2px solid var(--c, transparent); }
  .none { color: var(--dim); }

  .wait { display: grid; justify-items: center; gap: 12px; max-width: 400px; text-align: center; }
  .wait p { margin: 0; }
  .wait .words { justify-content: center; max-height: 45cqh; }
  .quiet { color: var(--muted); font-size: 13px; }
  .big { padding: 12px 44px; font-size: 16px; }

  @container (min-width: 700px) {
    .hunt { grid-template: auto minmax(0, 1fr) / auto minmax(0, 1fr); gap: 10px 28px; max-width: 760px; --size: min(100cqh - 150px, 420px); }
    .top { grid-column: 1 / -1; }
    .mine { padding-top: 38px; }
    .end { grid-template: minmax(0, 1fr) / auto minmax(0, 1fr); gap: 28px; max-width: 800px; align-items: start; }
    .small { --size: 210px; }
    .lists { max-height: 100cqh; }
  }
  @keyframes rise { from { transform: translateY(6px); opacity: 0; } }
</style>
