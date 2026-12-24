<script lang="ts">
  import { untrack } from "svelte";
  import type { BoardProps } from "../board";
  import { draw, loadDecks } from "../deck";
  import { about, LONGEST, type Know, type KnowMove } from "../rules/know";
  import Prompt from "./Prompt.svelte";
  import Say from "./Say.svelte";

  let { s, me, names, start, turn, play, keep }: BoardProps<Know, KnowMove> = $props();
  // svelte-ignore state_referenced_locally
  const decks = loadDecks(start);
  const it = $derived(about(s));
  const over = $derived(s.done.length >= s.rounds);
  const allIn = $derived(!s.now.includes(null));
  const q = (all: (readonly unknown[])[], i: number) => String(all[0][draw(start.opt, i)] ?? "");
  const poss = (seat: number) => (seat === me ? "you" : names[seat]);
  /** What I say about their guesses, before I send it. */
  let right = $state<boolean[]>([]);
  const same = (a: string, b: string) => a.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "") === b.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, "");
  $effect(() => {
    if (allIn) untrack(() => (right = s.now.map((x, i) => i !== it && same(x!, s.now[it]!))));
  });
</script>

{#await decks then all}
  {#if !all}<p>Update YaKluu to play: this game has questions yours doesn't know yet.</p>
  {:else}
    <div class="board">
      {#if !over}
        <Prompt top="About {poss(it)} · {s.done.length + 1} of {s.rounds}" text={q(all, s.done.length)} hue={335}>
          {#if it !== me}<p class="as">“me” is {names[it]}</p>{/if}
        </Prompt>
        {#if !allIn}
          {#if me >= 0 && s.now[me] === null}
            <Say {keep} name={String(s.done.length)} max={LONGEST} placeholder={it === me ? "Your true answer" : `What will ${names[it]} say?`} onsay={(say) => play({ say })} />
          {:else}<p class="wait">Waiting for {s.now.flatMap((x, i) => (x === null ? [names[i]] : [])).join(", ")}…</p>{/if}
        {:else}
          <div class="truth"><b>{names[it]}:</b> {s.now[it]}</div>
          {#each s.now as x, i (i)}
            {#if i !== it}
              <div class="guess"><span><b style:color="var(--p{i})">{names[i]}:</b> {x}</span>
                {#if it === me}<button class="mark" class:yes={right[i]} aria-pressed={right[i]} aria-label="{names[i]}'s guess is right" onclick={() => (right[i] = !right[i])}>{right[i] ? "✓ Right" : "✗ Wrong"}</button>{/if}
              </div>
            {/if}
          {/each}
          {#if it === me}<button class="btn go" disabled={!turn} onclick={() => play({ right: $state.snapshot(right) })}>Next question</button>
          {:else}<p class="wait">{names[it]} says who's right…</p>{/if}
        {/if}
      {/if}
      <ul>
        {#each s.done.map((r, i) => ({ r, i })).reverse() as { r, i } (i)}
          {@const a = about(s, i)}
          <li><span class="q">About {poss(a)}: {q(all, i)}</span><span><b>{r.says[a]}</b>
            {#each r.says as x, j (j)}{#if j !== a}<span class="g" class:yes={r.right[j]}>{r.right[j] ? "✓" : "✗"} {names[j]}: {x}</span>{/if}{/each}</span></li>
        {/each}
      </ul>
    </div>
  {/if}
{/await}

<style>
  .board { display: flex; flex-direction: column; align-items: center; gap: 12px; width: min(100%, 560px); height: 100%; }
  .as { margin: 6px 0 0; font-size: 13px; opacity: 0.75; }
  .wait { color: var(--muted); margin: 4px 0; }
  .truth, .guess { width: 100%; background: var(--panel2); border-radius: 13px; padding: 11px 14px; overflow-wrap: anywhere; }
  .truth { background: hsl(335 40% 26%); }
  .guess { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .mark { flex: none; border: 0; border-radius: 999px; padding: 7px 13px; background: var(--panel); color: var(--bad); font-weight: 600; }
  .mark.yes { background: var(--ok); color: #06281a; }
  ul { list-style: none; margin: 4px 0 0; padding: 0; width: 100%; flex: 1; min-height: 60px; overflow-y: auto; display: flex; flex-direction: column; gap: 8px; }
  li { background: var(--panel); border-radius: 12px; padding: 9px 13px; display: flex; flex-direction: column; gap: 3px; overflow-wrap: anywhere; }
  .q { color: var(--muted); font-size: 13px; }
  .g { display: block; font-size: 13px; color: var(--muted); }
  .g.yes { color: var(--ok); }
</style>
