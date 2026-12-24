<script lang="ts">
  import type { BoardProps } from "../board";
  import { LONGEST, type Lie, type LieMove } from "../rules/lie";

  let { s, me, names, turn, over, play, keep }: BoardProps<Lie, LieMove> = $props();
  // svelte-ignore state_referenced_locally
  let say = $state<string[]>(keep.get<string[]>("say") ?? ["", "", ""]);
  let lie = $state(-1);
  const ready = $derived(lie >= 0 && say.every((x) => x.trim()));
  const HINTS = ["I once…", "I can…", "I have never…"];
  const writing = $derived(me >= 0 && !s.said[me]);
  const missing = $derived(s.said.flatMap((x, i) => (x || i === me ? [] : [names[i]])));
  /** Their lie shows once I've guessed it; mine is mine. */
  const known = (seat: number) => !!over || seat === me || (me >= 0 && s.guess[me][seat] !== -1);
</script>

<div class="board">
  {#if writing}
    <h3>Write two true things about yourself, and a lie</h3>
    {#each say as _, i (i)}
      <div class="write" class:lie={lie === i}>
        <input bind:value={say[i]} maxlength={LONGEST} placeholder={HINTS[i]} aria-label="Thing {i + 1}" oninput={() => keep.set("say", $state.snapshot(say))} />
        <button class="btn" aria-pressed={lie === i} onclick={() => (lie = i)}>{lie === i ? "The lie" : "Lie?"}</button>
      </div>
    {/each}
    <button class="btn go" disabled={!turn || !ready} onclick={() => play({ say: $state.snapshot(say) as [string, string, string], lie })}>{lie < 0 ? "Mark the lie" : "Send"}</button>
    {#if missing.length < names.length - 1}<p class="wait">The others' show once you've sent yours.</p>{/if}
  {:else}
    {#each s.said as x, seat (seat)}
      {#if x}
        <section>
          <h4 style:color="var(--p{seat})">{seat === me ? "Yours" : names[seat]}{#if !known(seat) && me >= 0}<span> · tap the lie</span>{/if}</h4>
          {#each x.say as t, i (i)}
            {@const by = s.guess.flatMap((g, j) => (j !== seat && g[seat] === i ? [j] : []))}
            <button class="thing" class:lie={known(seat) && x.lie === i} class:picked={me >= 0 && s.guess[me][seat] === i} disabled={!turn || known(seat) || me < 0} onclick={() => play({ of: seat, lie: i })}>
              <span>{t}</span>
              {#if known(seat)}<span class="tag">{x.lie === i ? "Lie" : "True"}{#each by as j (j)}<i style:--c="var(--p{j})">{names[j]}</i>{/each}</span>{/if}
            </button>
          {/each}
        </section>
      {/if}
    {/each}
    {#if missing.length}<p class="wait">{missing.join(", ")} {missing.length === 1 ? "is" : "are"} still writing…</p>{/if}
  {/if}
</div>

<style>
  .board { display: flex; flex-direction: column; gap: 11px; width: min(100%, 560px); min-height: 100%; }
  h3 { margin: 3cqh 0 4px; text-align: center; text-wrap: balance; }
  h4 { margin: 6px 0; font-size: 15px; }
  h4 span { color: var(--muted); font-weight: 400; }
  .write { display: flex; gap: 8px; }
  .write.lie .btn { background: var(--bad); border-color: var(--bad); color: #fff; }
  input { flex: 1; min-width: 0; background: var(--panel2); border: 1px solid var(--line); border-radius: 12px; padding: 12px 13px; font-size: 16px; }
  .write.lie input { border-color: var(--bad); }
  .btn { flex: none; min-width: 78px; }
  section { display: flex; flex-direction: column; gap: 7px; }
  .thing { display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: wrap; text-align: left; background: var(--panel2); border: 1.5px solid var(--line); border-radius: 13px; padding: 12px 14px; overflow-wrap: anywhere; }
  .thing:hover:not(:disabled) { background: var(--hover); }
  .thing:disabled { cursor: default; }
  .thing.picked { border-color: var(--accent); }
  .thing.lie { background: hsl(0 40% 24%); }
  .tag { display: flex; gap: 6px; align-items: center; font-size: 12px; color: var(--muted); }
  i { font-style: normal; background: var(--c); color: #10131a; border-radius: 999px; padding: 2px 9px; }
  .wait { color: var(--muted); margin: 4px 0; text-align: center; }
</style>
