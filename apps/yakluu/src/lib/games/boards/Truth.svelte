<script lang="ts">
  import type { BoardProps } from "../board";
  import { draw, loadDecks } from "../deck";
  import { LONGEST, type Kind, type Truth, type TruthMove, type Turn } from "../rules/truth";
  import Prompt from "./Prompt.svelte";
  import Say from "./Say.svelte";

  let { s, me, names, start, turn, play, keep }: BoardProps<Truth, TruthMove> = $props();
  // svelte-ignore state_referenced_locally
  const decks = loadDecks(start);
  const seat = $derived(s.log.length % s.players);
  const ask = (all: (readonly unknown[])[], t: { kind: Kind; q: number }) => {
    const i = t.kind === "truth" ? 0 : 1;
    return String(all[i][draw(start.opt, t.q, i)] ?? "");
  };
  const luck = () => play({ pick: Math.random() < 0.5 ? "truth" : "dare" });
  const said = (t: Turn) => (t.said === null ? "Skipped" : t.said || (t.kind === "truth" ? "Answered out loud" : "Done"));
</script>

{#await decks then all}
  {#if !all}<p>Update YaKluu to play: this game has questions yours doesn't know yet.</p>
  {:else}
    <div class="board">
      {#if s.now}
        <Prompt top="{names[seat]} · {s.now.kind === 'truth' ? 'Truth' : 'Dare'} · {s.log.length + 1} of {s.rounds}" text={ask(all, s.now)} hue={s.now.kind === "truth" ? 225 : 345} />
        {#if seat === me}
          <Say {keep} name={String(s.log.length)} max={LONGEST} empty placeholder={s.now.kind === "truth" ? "Your answer (or say it on a call)" : "How did it go?"} button="Done" onsay={(done) => play({ done })} />
          <button class="btn ghost" disabled={!turn} onclick={() => play({ skip: true })}>Skip this one</button>
        {:else}<p class="wait">Waiting for {names[seat]}…</p>{/if}
      {:else if s.log.length < s.rounds}
        {#if seat === me}
          <h3>Truth or dare?</h3>
          <div class="two">
            <button class="big t" disabled={!turn} onclick={() => play({ pick: "truth" })}>Truth</button>
            <button class="big d" disabled={!turn} onclick={() => play({ pick: "dare" })}>Dare</button>
          </div>
          <button class="btn ghost" disabled={!turn} onclick={luck}>You decide for me</button>
        {:else}<h3>{names[seat]} picks: truth or dare?</h3>{/if}
      {/if}
      {#if s.log.length}
        <ul>
          {#each s.log.map((t, i) => ({ t, i })).reverse() as { t, i } (i)}
            <li class:skipped={t.said === null}>
              <span class="who" style:--c="var(--p{t.seat})">{names[t.seat]}</span> <span class="q">{ask(all, t)}</span>
              <span class="a">{said(t)}</span>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
{/await}

<style>
  .board { display: flex; flex-direction: column; align-items: center; gap: 14px; width: min(100%, 560px); height: 100%; }
  h3 { margin: 6cqh 0 4px; font-size: 22px; text-align: center; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; width: 100%; }
  .big { height: min(130px, 26cqh); border: 0; border-radius: 20px; font-size: 24px; font-weight: 700; color: #fff; transition: transform 140ms ease, filter 140ms ease; }
  .big:hover:not(:disabled) { transform: translateY(-3px); filter: brightness(1.12); }
  .t { background: linear-gradient(155deg, hsl(225 62% 58%), hsl(255 55% 42%)); }
  .d { background: linear-gradient(155deg, hsl(345 70% 60%), hsl(15 62% 44%)); }
  .wait { color: var(--muted); margin: 0; }
  ul { list-style: none; margin: 6px 0 0; padding: 0; width: 100%; flex: 1; min-height: 90px; overflow-y: auto; display: flex; flex-direction: column; gap: 8px; }
  li { background: var(--panel); border-radius: 12px; padding: 9px 13px; }
  .who { font-weight: 650; font-size: 13px; color: var(--c); }
  .q { color: var(--muted); font-size: 13px; }
  .a { display: block; margin-top: 2px; overflow-wrap: anywhere; }
  .skipped .a { color: var(--dim); }
</style>
