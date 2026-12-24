<script lang="ts">
  import { untrack } from "svelte";
  import type { BoardProps } from "../board";
  import { current, drawer, got, guessers, isClose, isOver, isRight, PART, PARTS, points, settled, TRIES, type Draw, type DrawMove } from "../rules/draw";
  import { COLORS, ERASER, HIGH, isInk, pack, simplify, SIZES, steps, unpack, WIDE, type Stroke } from "../words/ink";
  import DrawPaper from "./DrawPaper.svelte";

  let { s, me, names, turn, over, play, live, keep }: BoardProps<Draw, DrawMove> = $props();

  /** The drawing it's at. */
  const at = $derived(current(s));
  const total = $derived(s.offers.length);
  const now = $derived(s.drawings[at]);
  const artist = $derived(drawer(s, at));
  const mine = $derived(!over && artist === me);

  // How the last one went, until I go on.
  // svelte-ignore state_referenced_locally
  let seen = $state(keep.get<number>("seen") ?? 0);
  let leaf = $state(-1);
  const back = $derived(over ? (leaf >= 0 ? leaf : s.drawings.length - 1) : me >= 0 && at > seen ? at - 1 : -1);
  function next() {
    seen = at;
    keep.set("seen", seen);
  }

  // Drawing. What's on the paper is kept: closing the game loses nothing.
  const INK = PART * PARTS;
  /** A note to those watching is at most this long, and so is a stroke. */
  const NOTE = 3300;
  // svelte-ignore state_referenced_locally
  const kept = keep.get<{ at: number; ink: string }>("ink");
  // svelte-ignore state_referenced_locally
  let strokes = $state.raw<Stroke[]>(kept?.at === at && isInk(kept.ink, INK) ? unpack(kept.ink) : []);
  let before = $state.raw<Stroke[][]>([]);
  let line = $state.raw<Stroke | null>(null);
  let color = $state(0);
  let size = $state(0);
  let full = $state(false);
  let sending = $state(false);
  let failed = $state(false);
  const drawing = $derived(mine && !!now && !now.sent);
  /** Once a part is out it can't change anymore. */
  const fixed = $derived(sending || !!now?.parts.length);

  function change(to: Stroke[], from: number) {
    const ink = pack(to);
    full = ink.length > INK;
    if (full) return touch(strokes.length);
    before = [...before.slice(-60), strokes];
    strokes = to;
    keep.set("ink", { at, ink });
    touch(from);
  }
  function undo() {
    if (fixed || !before.length) return;
    const old = strokes;
    strokes = before[before.length - 1];
    before = before.slice(0, -1);
    full = false;
    keep.set("ink", { at, ink: pack(strokes) });
    const same = strokes.findIndex((x, i) => x !== old[i]);
    touch(same < 0 ? strokes.length : same);
  }

  // Sent from another device of mine: the next one begins with clean paper.
  $effect(() => {
    if (keep.get<{ at: number }>("ink")?.at !== at) [strokes, before] = [[], []];
  });

  let paper: HTMLElement | undefined = $state();
  let pointer = -1;
  let bulk = 0;
  const place = (e: PointerEvent) => {
    const r = paper!.getBoundingClientRect();
    const clamp = (x: number, most: number) => Math.max(0, Math.min(most, Math.round(x * most)));
    return [clamp((e.clientX - r.left) / r.width, WIDE), clamp((e.clientY - r.top) / r.height, HIGH)];
  };
  function down(e: PointerEvent) {
    if (fixed || pointer >= 0 || e.button) return;
    pointer = e.pointerId;
    paper!.setPointerCapture(pointer);
    line = { color, size, points: place(e) };
    bulk = 0;
  }
  function move(e: PointerEvent) {
    if (e.pointerId !== pointer || !line) return;
    const all = e.getCoalescedEvents?.() ?? [];
    let p = line.points;
    for (const one of all.length ? all : [e]) {
      const [x, y] = place(one);
      const [dx, dy] = [x - p[p.length - 2], y - p[p.length - 1]];
      if (Math.hypot(dx, dy) < 2) continue;
      p = [...p, x, y];
      bulk += 2 * steps(dx, dy);
      if (bulk < NOTE - 400) continue;
      // Too long for one note: go on with another from here.
      line = { ...line, points: p };
      lay();
      p = [x, y];
      bulk = 0;
    }
    line = { ...line, points: p };
    touch(strokes.length);
  }
  function lay() {
    // Packed and unpacked, it looks here as it does to the others.
    if (line) change([...strokes, ...unpack(pack([{ ...line, points: simplify(line.points) }]))], strokes.length);
  }
  function up(e: PointerEvent) {
    if (e.pointerId !== pointer) return;
    pointer = -1;
    lay();
    line = null;
  }
  function keydown(e: KeyboardEvent) {
    if (!drawing || !(e.ctrlKey || e.metaKey) || e.shiftKey || e.key.toLowerCase() !== "z" || (e.target as HTMLElement).closest("input, textarea")) return;
    e.preventDefault();
    undo();
  }

  async function send() {
    if (sending || !now) return;
    sending = true;
    failed = false;
    // What went out before stays. If that was from another device of mine, it's all there is.
    const parts = pack(strokes).match(new RegExp(`.{1,${PART}}`, "g")) ?? [];
    const first = now.parts.length;
    const last = Math.max(parts.length - 1, first);
    for (let k = first; k <= last && !failed; k++) failed = !(await play(k < last ? { d: parts[k] } : { d: parts[k] ?? "", end: 1 }));
    sending = false;
    if (failed) return;
    strokes = [];
    before = [];
  }

  // Whoever's there watches it being drawn: the strokes that changed go out about 8 times a second.
  let stale = Infinity;
  const touch = (from: number) => (stale = Math.min(stale, from));
  let watched = $state.raw<(Stroke | undefined)[]>([]);
  const going = $derived(!over && !!now && !now.sent);
  $effect(() => {
    if (!going) return;
    const [i, from] = [at, artist];
    if (me === from) {
      touch(0);
      const off = live.on((_, d) => void (d?.ask === i && touch(0)));
      const t = setInterval(() => {
        if (stale === Infinity) return;
        const all = line ? [...strokes, { ...line, points: simplify(line.points) }] : strokes;
        const n = Math.min(stale, all.length);
        let ink = "";
        let k = n;
        for (; k < all.length; k++) {
          const one = pack([all[k]]);
          if (ink && ink.length + one.length >= NOTE) break;
          ink += (ink ? "." : "") + one;
        }
        stale = k < all.length ? k : Infinity;
        live.send({ at: i, n, all: all.length, ink });
      }, 130);
      return () => (clearInterval(t), off());
    }
    watched = [];
    let asked = 0;
    const ask = () => {
      if (Date.now() - asked < 2000) return;
      asked = Date.now();
      live.send({ ask: i });
    };
    const off = live.on((seat, d) => {
      if (seat !== from || d?.at !== i || !Number.isInteger(d.n) || !Number.isInteger(d.all) || d.n < 0 || d.all < d.n || d.all > INK || !isInk(d.ink, 2 * NOTE)) return;
      const list = Array.from({ length: d.all }, (_, k) => watched[k]);
      unpack(d.ink).forEach((one, k) => d.n + k < d.all && (list[d.n + k] = one));
      watched = list;
      // Some got lost, or came before I did.
      if (list.includes(undefined) && d.n + unpack(d.ink).length >= d.all) ask();
    });
    if (me >= 0) ask();
    return off;
  });
  const seeing = $derived(watched.filter((x) => x !== undefined));

  // The finished drawing, stroke by stroke.
  const picture = $derived(unpack((s.drawings[back >= 0 ? back : at]?.parts ?? []).join("")));
  const length = $derived(picture.reduce((n, x) => n + x.points.length / 2, 0));
  let upto = $state(Infinity);
  let runs = $state(0);
  $effect(() => {
    // Again when asked, and for each new one.
    void runs;
    if (back >= 0 || !now?.sent || mine) return;
    upto = Infinity;
    if (!untrack(() => runs) && matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const most = length;
    const step = Math.max(0.5, most / 200);
    upto = 0;
    const t = setInterval(() => {
      upto += step;
      if (upto < most) return;
      upto = Infinity;
      clearInterval(t);
    }, 40);
    return () => clearInterval(t);
  });

  // Guessing.
  let draft = $state("");
  let note = $state("");
  const guesses = $derived(me >= 0 && now ? now.tries[me] : []);
  const done = $derived(me >= 0 && !!now && (mine || settled(now, me)));
  async function guess(e: SubmitEvent) {
    e.preventDefault();
    const g = draft.trim();
    if (!g || !turn || !now) return;
    if (guesses.some((x) => isRight(x, g))) return (note = "You already tried that");
    note = "";
    draft = "";
    if (await play({ g })) return;
    draft ||= g;
    note = "That didn't work. Try again";
  }
  const tries = (n: number) => `${n} ${n === 1 ? "try" : "tries"}`;
</script>

<svelte:window onkeydown={keydown} />

{#snippet how(i: number)}
  {@const d = s.drawings[i]}
  <ul class="how">
    {#each guessers(s, i) as seat (seat)}
      <li>
        <b style:--c="var(--p{seat})">{names[seat]}</b>
        <span class:ok={got(d, seat)}>{got(d, seat) ? `Got it in ${tries(d.tries[seat].length)}: +${points(s, i, seat)}` : `${tries(d.tries[seat].length)}`}</span>
        {#each d.tries[seat] as t, k (k)}{#if !isRight(t, d.word)}<i>{t}</i>{/if}{/each}
      </li>
    {/each}
  </ul>
{/snippet}

{#if s.offers.some((o) => o.includes(""))}
  <p class="quiet">This game has newer words than your YaKluu. Update it to play.</p>
{:else if back >= 0}
  {@const d = s.drawings[back]}
  <div class="show">
    <div class="paper"><DrawPaper strokes={picture} label="{names[drawer(s, back)]}: {d.word}" /></div>
    <div class="side">
      <p class="quiet">{drawer(s, back) === me ? "You drew" : `${names[drawer(s, back)]} drew`}</p>
      <h3 class="word">{d.word}</h3>
      {@render how(back)}
      {#if points(s, back, drawer(s, back))}<p class="quiet">+{points(s, back, drawer(s, back))} for {drawer(s, back) === me ? "you" : names[drawer(s, back)]}</p>{/if}
      {#if over}
        <div class="leaf">
          <button class="btn" aria-label="Drawing before" disabled={back === 0} onclick={() => (leaf = back - 1)}>‹</button>
          <span>{back + 1} of {s.drawings.length}</span>
          <button class="btn" aria-label="Drawing after" disabled={back === s.drawings.length - 1} onclick={() => (leaf = back + 1)}>›</button>
        </div>
      {:else}<button class="btn go" onclick={next}>{mine ? "My turn to draw" : "Next drawing"}</button>{/if}
    </div>
  </div>
{:else if over}
  <p class="quiet">Nothing was drawn.</p>
{:else if !now}
  <div class="pick">
    <p class="quiet">Drawing {at + 1} of {total}</p>
    {#if mine}
      <h3>What will you draw?</h3>
      {#each s.offers[at] as word, w (w)}<button class="btn choice" disabled={!turn} onclick={() => play({ w })}>{word}</button>{/each}
      <p class="quiet">Don't write letters or numbers.</p>
    {:else}<h3>{names[artist]} is choosing a word</h3>{/if}
  </div>
{:else if drawing}
  <div class="show draws">
    <!-- Pointers only: drawing isn't something a keyboard can do. -->
    <div class="paper pen" class:fixed bind:this={paper} role="application" aria-label="Paper to draw on" onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}>
      <DrawPaper strokes={line ? [...strokes, line] : strokes} label="Your drawing" />
    </div>
    <div class="side">
      <p class="task">Draw <b>{now.word}</b></p>
      {#if fixed}
        {#if failed || !sending}<button class="btn go" onclick={send}>Send the rest</button>{:else}<p class="quiet">Sending…</p>{/if}
      {:else}
        <div class="colors" role="group" aria-label="Colors">
          {#each COLORS as [name, c], i (name)}<button class="color" class:on={color === i} aria-label={name} aria-pressed={color === i} style:--c={c} onclick={() => (color = i)}></button>{/each}
        </div>
        <div class="tools">
          {#each SIZES as _, i (i)}<button class="tool" class:on={size === i} aria-label={["Thin", "Medium", "Thick"][i]} aria-pressed={size === i} onclick={() => (size = i)}><i style:--d="{[5, 10, 17][i]}px"></i></button>{/each}
          <button class="tool" class:on={color === ERASER} aria-label="Eraser" title="Eraser" aria-pressed={color === ERASER} onclick={() => (color = ERASER)}>
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M14 4l6 6-10 10H7l-4-4zM8.500 9.500l6 6M10 20h10" /></svg></button>
          <button class="tool" aria-label="Undo" title="Undo" disabled={!before.length} onclick={undo}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 5L4 9l4 4M4 9h10a5.500 5.500 0 010 11H9" /></svg></button>
          <button class="tool" aria-label="Clear" title="Clear" disabled={!strokes.length} onclick={() => change([], 0)}><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" /></svg></button>
          <button class="btn go send" disabled={!strokes.length || !turn} onclick={send}>Send it</button>
        </div>
        {#if full}<p class="quiet" role="status">That's all the ink there is. Undo something, or send it.</p>{/if}
      {/if}
    </div>
  </div>
{:else}
  <div class="show">
    <div class="paper"><DrawPaper strokes={now.sent ? picture : seeing} upto={now.sent ? upto : Infinity} label="{mine ? 'Your' : `${names[artist]}'s`} drawing" /></div>
    <div class="side">
      {#if !now.sent}
        <p class="quiet">{names[artist]} is drawing. You can guess when it's finished.</p>
      {:else}
        {#if !mine}<button class="btn ghost again" onclick={() => runs++}>Watch it again</button>{/if}
        {#if mine}<p class="task">You drew <b>{now.word}</b></p>
        {:else if me >= 0 && got(now, me)}<p class="task">You got it: <b>{now.word}</b> +{points(s, at, me)}</p>
        {:else if done}<p class="task">No tries left. You'll see the word when everybody's done.</p>
        {:else if me >= 0}
          <form onsubmit={guess}>
            <input bind:value={draft} maxlength="40" placeholder="What is it?" aria-label="Your guess" autocomplete="off" autocapitalize="off" spellcheck="false" enterkeyhint="send" />
            <button class="btn go" disabled={!draft.trim() || !turn}>Guess</button>
          </form>
          <p class="quiet" role="status">{note || `${tries(TRIES - guesses.length)} left`}</p>
        {/if}
        {#if me >= 0 && !mine && !got(now, me)}
          <ul class="mine">{#each [...guesses].reverse() as t (t)}<li class:close={isClose(t, now.word)}>{t}{#if isClose(t, now.word)}<b>Close</b>{/if}</li>{/each}</ul>
        {/if}
        {#if mine || (me >= 0 && got(now, me))}{@render how(at)}
        {:else}
          <!-- How the others do, but not what they guessed. -->
          <ul class="how">{#each guessers(s, at).filter((x) => x !== me) as seat (seat)}<li><b style:--c="var(--p{seat})">{names[seat]}</b><span class:ok={got(now, seat)}>{got(now, seat) ? "Got it" : tries(now.tries[seat].length)}</span></li>{/each}</ul>
        {/if}
      {/if}
    </div>
  </div>
{/if}

<style>
  .quiet { margin: 0; color: var(--muted); font-size: 13px; }
  h3 { margin: 0; font-size: 20px; }
  .pick { display: grid; gap: 12px; justify-items: center; text-align: center; }
  .choice { min-width: 240px; padding: 14px 20px; font-size: 18px; font-weight: 650; }
  .show { width: 100%; max-height: 100%; overflow-y: auto; display: grid; justify-items: center; align-content: start; gap: 12px; }
  .paper { width: min(100%, 100cqh * 0.8, 640px); }
  .pen { touch-action: none; user-select: none; -webkit-user-select: none; -webkit-touch-callout: none; cursor: crosshair; }
  .pen.fixed { cursor: default; opacity: 0.7; }
  .side { width: 100%; display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; justify-items: center; align-content: start; text-align: center; }
  .task { margin: 0; color: var(--muted); }
  .task b, .word { color: var(--text); font-size: 20px; text-transform: capitalize; }
  .word { animation: pop 260ms ease-out; }
  .colors, .tools { display: flex; flex-wrap: wrap; gap: 6px; justify-content: center; }
  .color, .tool { width: 38px; height: 38px; padding: 0; border-radius: 11px; border: 2px solid transparent; display: grid; place-items: center; background: var(--panel2); }
  .color::before { content: ""; width: 26px; height: 26px; border-radius: 50%; background: var(--c); box-shadow: 0 0 0 1.5px rgba(255, 255, 255, 0.5); }
  .color.on, .tool.on { border-color: var(--accent); }
  .tool:disabled { opacity: 0.4; cursor: default; }
  .tool i { width: var(--d); height: var(--d); border-radius: 50%; background: var(--text); }
  .tool svg { width: 21px; height: 21px; fill: none; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; }
  .send { padding: 0 18px; }
  form { display: flex; gap: 8px; width: min(100%, 360px); }
  /* 16px: iPhones zoom in on anything smaller. */
  input { flex: 1; min-width: 0; font-size: 16px; padding: 9px 12px; border-radius: 10px; border: 1px solid var(--line); background: var(--panel2); }
  input:focus { border-color: var(--accent); outline: none; }
  ul { list-style: none; margin: 0; padding: 0; }
  .mine { display: flex; flex-wrap: wrap; gap: 6px; justify-content: center; }
  .mine li { background: var(--panel2); border-radius: 8px; padding: 3px 10px; color: var(--muted); text-decoration: line-through; animation: pop 160ms ease-out; }
  .mine li.close { color: var(--warn); text-decoration: none; }
  .mine li b { margin-left: 7px; font-size: 12px; }
  .how { display: grid; gap: 7px; justify-items: center; font-size: 13px; }
  .how li { display: flex; flex-wrap: wrap; gap: 4px 8px; justify-content: center; align-items: baseline; color: var(--muted); }
  .how b { color: var(--text); border-bottom: 2px solid var(--c); }
  .how .ok { color: var(--ok); }
  .how i { font-style: normal; background: var(--panel2); border-radius: 6px; padding: 1px 7px; }
  .again { padding: 5px 12px; font-size: 13px; }
  .leaf { display: flex; align-items: center; gap: 14px; }
  .leaf .btn { font-size: 20px; line-height: 1; padding: 9px 16px; }

  @container (min-width: 640px) {
    .show { grid-template-columns: auto minmax(0, 220px); gap: 20px; justify-content: center; align-items: center; }
    .paper { width: min(100cqw - 250px, (100cqh - 10px) * 4 / 3, 760px); }
    .side { gap: 14px; }
    .colors { display: grid; grid-template-columns: repeat(4, 1fr); gap: 8px; }
    .color, .tool { width: 44px; height: 44px; }
    .tools { gap: 8px; max-width: 160px; }
    .send { width: 100%; height: 44px; }
    form { flex-direction: column; width: 100%; }
    input { flex: none; }
  }
  @keyframes pop { from { transform: scale(0.8); opacity: 0; } }
</style>
