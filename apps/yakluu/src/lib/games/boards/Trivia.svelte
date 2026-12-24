<script lang="ts">
  import { untrack } from "svelte";
  import type { BoardProps } from "../board";
  import { draw, loadDecks } from "../deck";
  import type { Question } from "../questions/trivia";
  import { answered, order, TIME, type Answer, type Trivia } from "../rules/trivia";
  import { pressed } from "../words/keys";

  let { s, me, names, start, turn, over, play, keep }: BoardProps<Trivia, Answer> = $props();

  let deck = $state.raw<readonly Question[] | null>(null);
  let trouble = $state("");
  // svelte-ignore state_referenced_locally
  loadDecks(start).then(
    (d) => (d ? (deck = d[0] as Question[]) : (trouble = "This game has newer questions than your YaKluu. Update it to play.")),
    () => (trouble = "Couldn't get the questions. Close the game and open it again."),
  );

  const mine = $derived(me < 0 ? [] : s.answers[me]);
  const n = $derived(mine.length);
  // Which question I'm at and since when. Kept: closing the game doesn't stop the clock.
  // svelte-ignore state_referenced_locally
  let clock = $state.raw(keep.get<{ i: number; from: number }>("clock") ?? { i: -1, from: 0 });
  const asking = $derived(!over && me >= 0 && n < s.rounds && clock.i === n);
  let left = $state(TIME);
  let picked = $state(-2);
  let stuck = $state(false);

  /** The question on screen: mine to answer, or one to look back at. */
  let back = $state(-1);
  const at = $derived(asking ? n : back >= 0 ? back : Math.max(0, n - 1));
  const q = $derived(deck?.[draw(start.opt, at)]);
  const places = $derived(order(s.seed, at));
  const looking = $derived(!asking && (!!over || n > 0));
  /** All of mine are done: any can be looked at. */
  const leaf = $derived(!!over || n === s.rounds);
  const waiting = $derived(names.filter((_, i) => i !== me && !s.answers[i][at]));
  const late = $derived(names.filter((_, i) => s.answers[i][at]?.a === -1));

  function next() {
    if (!deck || !turn) return;
    picked = -2;
    left = TIME;
    clock = { i: n, from: Date.now() };
    keep.set("clock", clock);
  }
  const spent = () => Math.max(0, Math.min(TIME, Math.round((Date.now() - clock.from) / 100)));
  async function answer(a: number) {
    if (!asking || !turn || picked !== -2) return;
    picked = a;
    const t = a < 0 ? TIME : spent();
    stuck = !(await play({ a, t }));
    if (stuck) picked = -2;
  }
  $effect(() => {
    if (!asking) return;
    const tick = () => {
      left = TIME - spent();
      if (left <= 0 && !stuck) answer(-1);
    };
    untrack(tick);
    const t = setInterval(tick, 100);
    return () => clearInterval(t);
  });

  function keydown(e: KeyboardEvent) {
    const key = me < 0 ? null : pressed(e);
    if (key === null) return;
    if (asking && deck && /^[1-4]$/.test(key)) answer(Number(key) - 1);
    else if (key === "Enter" && !asking && !leaf) next();
    else if (leaf && key === "ArrowLeft") back = Math.max(0, at - 1);
    else if (leaf && key === "ArrowRight") back = Math.min(s.rounds - 1, at + 1);
    else return;
    e.preventDefault();
  }
  const list = (who: string[]) => who.map((x) => (x === "You" && who[0] !== x ? "you" : x)).join(", ");
</script>

<svelte:window onkeydown={keydown} />

{#if trouble}
  <p class="quiet">{trouble}</p>
{:else if me < 0 && !over}
  <div class="intro">
    {#each names as name, i (i)}<p><i style:background="var(--p{i})"></i>{name}: {s.answers[i].length} of {s.rounds}</p>{/each}
    <p class="quiet">You'll see the answers when they're all done.</p>
  </div>
{:else if !asking && !looking}
  <div class="intro">
    <h3>{s.rounds} questions, {TIME / 10} seconds each</h3>
    <p class="quiet">A right answer is 100 points, and up to 50 more for being fast. You can stop between questions, but not in the middle of one.</p>
    <button class="btn go big" disabled={!deck || !turn} onclick={next}>Start</button>
  </div>
{:else if q}
  <div class="quiz">
    <div class="top">
      <span>Question {at + 1} of {s.rounds}</span>
      {#if asking}
        <span class="bar" role="timer" aria-label="{Math.ceil(left / 10)} seconds left"><i class:soon={left < 50} style:width="{(left / TIME) * 100}%"></i></span>
        <b class:soon={left < 50}>{Math.ceil(left / 10)}</b>
      {/if}
    </div>
    {#key at}<h3 class="q">{q[0]}</h3>{/key}
    <div class="options">
      {#each places as which, i (i)}
        {#if asking}
          <button class="option" class:picked={picked === i} disabled={!turn || picked !== -2} onclick={() => answer(i)}><span class="n">{i + 1}</span><span>{q[which + 1]}</span></button>
        {:else}
          {@const chose = mine[at]?.a === i}
          <div class="option" class:right={which === 0} class:wrong={chose && which !== 0}>
            <span class="n">{#if which === 0}<span role="img" aria-label="Right">✓</span>{:else if chose}<span role="img" aria-label="Wrong">✗</span>{:else}{i + 1}{/if}</span>
            <span>{q[which + 1]}</span>
            <span class="who">{#each names as name, k (k)}{#if s.answers[k][at]?.a === i}<b style:--c="var(--p{k})">{name}</b>{/if}{/each}</span>
          </div>
        {/if}
      {/each}
    </div>
    {#if stuck && left > 0}<p class="quiet">Your answer didn't go out. Choose it again.</p>
    {:else if stuck}<button class="btn" onclick={() => answer(-1)}>Your answer didn't go out. Try again</button>{/if}
    {#if !asking}
      {@const how = me < 0 ? null : answered(s, me, at)}
      <div class="after">
        {#if how}<p class="how" class:good={how.right}>{how.right ? `Right: +${how.points}` : how.a < 0 ? "Time's up" : "Not this time"}</p>{/if}
        {#if late.some((x) => x !== "You")}<p class="quiet">Ran out of time: {list(late)}</p>{/if}
        {#if waiting.length}<p class="quiet">{over ? "Didn't answer" : "Still to answer"}: {list(waiting)}</p>{/if}
      </div>
      {#if leaf}
        <div class="leaf">
          <button class="btn" aria-label="Question before" disabled={at === 0} onclick={() => (back = at - 1)}>‹</button>
          <div class="dots" aria-hidden="true">{#each { length: s.rounds } as _, i (i)}<i class:on={i === at} class:good={me >= 0 && answered(s, me, i)?.right}></i>{/each}</div>
          <button class="btn" aria-label="Question after" disabled={at === s.rounds - 1} onclick={() => (back = at + 1)}>›</button>
        </div>
      {:else}<button class="btn go big" disabled={!turn} onclick={next}>Next question</button>{/if}
    {/if}
  </div>
{/if}

<style>
  .quiet { margin: 0; color: var(--muted); font-size: 13px; text-align: center; }
  .intro { display: grid; justify-items: center; gap: 14px; max-width: 380px; text-align: center; }
  .intro p { margin: 0; }
  .intro i { display: inline-block; width: 10px; height: 10px; border-radius: 50%; margin-right: 8px; }
  h3 { margin: 0; font-size: 20px; line-height: 1.3; }
  .big { padding: 12px 40px; font-size: 16px; justify-self: center; }
  .quiz { width: min(100%, 680px); max-height: 100%; overflow-y: auto; display: grid; gap: 16px; padding: 4px; }
  .top { display: flex; align-items: center; gap: 12px; color: var(--muted); font-size: 13px; }
  .top b { min-width: 1.6em; text-align: right; font-size: 18px; color: var(--text); font-variant-numeric: tabular-nums; }
  .top b.soon { color: var(--bad); }
  .bar { flex: 1; height: 8px; border-radius: 4px; background: var(--panel2); overflow: hidden; }
  .bar i { display: block; height: 100%; border-radius: 4px; background: var(--accent); transition: width 100ms linear; }
  .bar i.soon { background: var(--bad); }
  .q { text-align: center; min-height: 2.6em; display: grid; place-items: center; animation: rise 220ms ease-out; }
  .options { display: grid; gap: 10px; }
  .option { display: flex; align-items: center; gap: 12px; min-height: 54px; padding: 8px 14px 8px 10px; border: 1.5px solid var(--line); border-radius: 14px; background: var(--panel2); color: var(--text); font-size: 16px; text-align: left;
    transition: background-color 120ms ease, border-color 120ms ease; }
  button.option:hover:not(:disabled) { background: var(--hover); }
  .option.picked { border-color: var(--accent); }
  .n { flex: none; width: 28px; height: 28px; display: grid; place-items: center; border-radius: 50%; background: var(--panel); color: var(--muted); font-size: 13px; font-weight: 700; }
  .option.right { border-color: var(--ok); background: color-mix(in srgb, var(--ok) 18%, var(--panel2)); }
  .right .n { background: var(--ok); color: #06281a; }
  .option.wrong { border-color: var(--bad); }
  .wrong .n { background: var(--bad); color: #2d0605; }
  .who { margin-left: auto; display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 4px; }
  .who b { font-size: 12px; font-weight: 600; background: var(--panel); border-radius: 999px; padding: 2px 9px; border: 1.5px solid var(--c); max-width: 110px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; animation: rise 200ms ease-out; }
  .after { display: grid; justify-items: center; gap: 4px; }
  .how { margin: 0; font-weight: 700; font-size: 16px; color: var(--muted); }
  .how.good { color: var(--ok); }
  .leaf { display: flex; justify-content: center; align-items: center; gap: 14px; }
  .leaf .btn { font-size: 20px; line-height: 1; padding: 9px 16px; }
  .dots { display: flex; flex-wrap: wrap; gap: 5px; }
  .dots i { width: 9px; height: 9px; border-radius: 50%; background: var(--line); }
  .dots i.good { background: var(--ok); }
  .dots i.on { outline: 2px solid var(--text); outline-offset: 1px; }
  @container (min-width: 600px) { .options { grid-template-columns: 1fr 1fr; } }
  @keyframes rise { from { transform: translateY(6px); opacity: 0; } }
</style>
