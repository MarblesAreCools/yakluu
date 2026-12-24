<script lang="ts">
  // The end of a race everyone runs alone: sends my result, waits for the others, ranks them.
  import type { BoardProps } from "../board";
  import { ranking, said, type Best, type BestMove } from "../rules/best";

  let { s, me, names, over, play, result }: Pick<BoardProps<Best, BestMove>, "s" | "me" | "names" | "over" | "play"> & { /** Mine, until it's sent. */ result: BestMove | null } = $props();
  let failed = $state(false);
  const unsent = $derived(me >= 0 && !s.done[me] ? result : null);
  /** Someone who only watches sees the scores at the end. */
  const shown = $derived(!!over || (me >= 0 && !!s.done[me]));
  const list = $derived(shown ? ranking(s) : s.done.map((got, seat) => ({ got, seat, place: 0 })));

  async function send() {
    failed = false;
    if (unsent) failed = !(await play(unsent));
  }
  // By itself once; after that there's a button.
  let tried = false;
  $effect(() => {
    if (!unsent || tried) return;
    tried = true;
    send();
  });
</script>

<div class="race">
  {#if unsent}
    <p class="big">{said(unsent)}</p>
    {#if failed}<p>Your result didn't go out yet.</p><button class="btn primary" onclick={send}>Send it</button>{:else}<p>Sending your result…</p>{/if}
  {:else}
    <h3>{over ? "Ranking" : "So far"}</h3>
    <ol>
      {#each list as { seat, place, got }, i (seat)}
        <li class:won={over?.win.includes(seat)} style:--c="var(--p{seat})" style:--i={i}>
          <span class="place">{place || ""}</span><span class="name">{names[seat]}</span><b class:wait={!got}>{!got ? "still playing" : shown ? said(got) : "finished"}</b>
        </li>
      {/each}
    </ol>
  {/if}
</div>

<style>
  .race { width: min(400px, 100cqw - 16px); display: flex; flex-direction: column; align-items: center; gap: 12px; text-align: center; }
  p { margin: 0; color: var(--muted); }
  .big { font-size: 34px; font-weight: 700; color: var(--text); }
  h3 { margin: 0; font-size: 15px; color: var(--muted); }
  ol { list-style: none; margin: 0; padding: 0; width: 100%; display: flex; flex-direction: column; gap: min(7px, 1cqh); }
  li { display: flex; align-items: center; gap: 12px; background: var(--panel); border: 1.5px solid transparent; border-radius: 12px; padding: min(11px, 1.6cqh) 14px; animation: rise 300ms ease calc(var(--i) * 60ms) backwards; }
  .won { border-color: var(--ok); background: color-mix(in srgb, var(--ok) 12%, var(--panel)); }
  .place { width: 1.3em; font-weight: 700; font-size: 17px; color: var(--muted); }
  .won .place { color: var(--ok); }
  .name { flex: 1; min-width: 0; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .name::before { content: ""; display: inline-block; width: 9px; height: 9px; border-radius: 50%; background: var(--c); margin-right: 9px; }
  b { font-variant-numeric: tabular-nums; }
  .wait { font-weight: 400; color: var(--muted); }
  @keyframes rise { from { transform: translateY(10px); opacity: 0; } }
</style>
