<script lang="ts">
  // Four games that ask everyone the same thing. The others' answers show once I've given mine.
  import type { BoardProps } from "../board";
  import { draw, loadDecks } from "../deck";
  import type { Choose } from "../rules/choose";
  import Prompt from "./Prompt.svelte";

  let { s, me, names, start, turn, play }: BoardProps<Choose, number> = $props();
  // svelte-ignore state_referenced_locally
  const decks = loadDecks(start);
  /** Watching: as far as everyone's got. */
  const mine = $derived(me >= 0 ? s.a[me].length : Math.min(...s.a.map((l) => l.length)));
  // svelte-ignore state_referenced_locally
  let at = $state(Math.min(mine, s.rounds - 1));
  const answered = $derived(at < mine);

  const TITLE: Record<string, [string, number]> = {
    rather: ["Would you rather", 265], never: ["Never have I ever", 20], likely: ["Who's most likely to", 38], pick: ["This or that?", 185],
  };
  const [title, hue] = $derived(TITLE[start.g] ?? ["", 230]);
  function ask(all: (readonly unknown[])[], i: number): { text: string; options: string[] } {
    const q = all[0][draw(start.opt, i)] as string | [string, string];
    if (Array.isArray(q)) return { text: "", options: q.map((x) => x[0].toUpperCase() + x.slice(1)) };
    if (start.g === "likely") return { text: q, options: names };
    return { text: q, options: ["I have", "I haven't"] };
  }
  /** Who picked `o`: those whose answer to this one is in. */
  const who = (o: number) => s.a.flatMap((l, seat) => (l[at] === o ? [seat] : []));
  const missing = $derived(s.a.flatMap((l, seat) => (l.length <= at ? [names[seat]] : [])));
  const verdict = $derived.by(() => {
    if (missing.length) return `Waiting for ${missing.join(", ")}`;
    return s.a.every((l) => l[at] === s.a[0][at]) ? (s.a.length > 2 ? "You all agree" : "Same!") : s.a.length > 2 ? "Not everyone agrees" : "Different!";
  });

  async function pick(o: number) {
    if (turn && !answered) await play(o);
  }
</script>

{#await decks then all}
  {#if !all}<p>Update YaKluu to play: this game has questions yours doesn't know yet.</p>
  {:else}
    {@const q = ask(all, at)}
    <div class="board">
      <Prompt top="{at + 1} of {s.rounds}" text={q.text ? `${title} ${q.text}` : start.g === "rather" ? `${title}…` : title} {hue} />
      <div class="opts" class:row={q.options.length === 2} class:many={q.options.length > 4}>
        {#each q.options as o, i (i)}
          {@const by = answered || me < 0 ? who(i) : []}
          <button class="opt" class:mine={answered && s.a[me]?.[at] === i} style:--h={hue + i * 40} disabled={!turn || answered} aria-pressed={answered && s.a[me]?.[at] === i} onclick={() => pick(i)}>
            <span>{o}</span>
            {#if answered}<span class="by">{#each by as seat (seat)}<i style:--c="var(--p{seat})">{names[seat]}</i>{/each}</span>{/if}
          </button>
        {/each}
      </div>
      <div class="foot">
        <button class="btn ghost" aria-label="The one before" disabled={at === 0} onclick={() => at--}>‹</button>
        <span class="v" class:same={answered && !missing.length} role="status">{answered ? verdict : me >= 0 ? "Pick one. They'll see it once they've picked too." : ""}</span>
        <button class="btn" class:primary={answered} aria-label="Next" disabled={!answered || at + 1 >= s.rounds} onclick={() => at++}>Next ›</button>
      </div>
    </div>
  {/if}
{/await}

<style>
  .board { display: flex; flex-direction: column; justify-content: center; gap: 14px; width: min(100%, 600px); min-height: 100%; }
  .opts { display: grid; gap: 10px; }
  .opts.row { grid-template-columns: 1fr 1fr; }
  .opts.many { grid-template-columns: 1fr 1fr; }
  .opt { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; min-height: 58px; padding: 14px; border-radius: 18px; border: 2px solid transparent;
    background: linear-gradient(155deg, hsl(var(--h) 34% 30%), hsl(var(--h) 34% 21%)); font-size: 17px; font-weight: 600; line-height: 1.3; overflow-wrap: anywhere; transition: transform 140ms ease, filter 140ms ease, border-color 140ms ease; }
  .row .opt { min-height: min(150px, 30cqh); }
  .opt:hover:not(:disabled) { transform: translateY(-2px); filter: brightness(1.2); }
  .opt:disabled { cursor: default; }
  .opt.mine { border-color: #fff; }
  .by { display: flex; flex-wrap: wrap; gap: 5px; justify-content: center; min-height: 24px; }
  i { font-style: normal; font-size: 12px; background: var(--c); color: #10131a; border-radius: 999px; padding: 2px 10px; }
  .foot { display: flex; align-items: center; justify-content: space-between; gap: 10px; }
  .v { color: var(--muted); font-size: 14px; text-align: center; }
  .v.same { color: var(--text); font-weight: 600; }
</style>
