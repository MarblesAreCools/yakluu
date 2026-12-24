<script lang="ts">
  import type { BoardProps } from "../board";
  import { HANDS, score, winner, type Rps, type RpsMove } from "../rules/rps";

  let { s, me, names, turn, over, play }: BoardProps<Rps, RpsMove> = $props();
  const left = $derived(Math.max(me, 0));
  const last = $derived(s.rounds.at(-1));
  /** I've chosen, the other hasn't. */
  const mine = $derived(me < 0 ? null : s.picks[me]);
  const told = $derived.by(() => {
    if (mine !== null) return `You chose ${HANDS[mine].toLowerCase()}. Waiting for ${names[1 - me]}.`;
    const ready = names.filter((_, i) => s.picks[i] !== null).map((n) => `${n} has chosen.`);
    if (ready.length) return ready.join(" ");
    if (!last) return "";
    const won = winner(last);
    if (won === -1) return `Both ${HANDS[last[0]].toLowerCase()}. Again!`;
    const how = `${HANDS[last[won]]} ${last[won] === 2 ? "beat" : "beats"} ${HANDS[last[1 - won]].toLowerCase()}.`;
    return over ? how : `${how} ${won === me ? "Your round." : `${names[won]}'s round.`}`;
  });
</script>

{#snippet hand(h: number)}
  <svg viewBox="0 0 64 64" aria-hidden="true">
    {#if h === 0}<path d="M8 40L15 20L32 9L50 17L57 37L47 54L20 55z" fill="#8d97ad" /><path d="M15 20L32 9L50 17L34 27z" fill="#b8c1d4" /><path d="M34 27L50 17L57 37L41 42z" fill="#a0aac0" /><path d="M8 40L15 20L34 27L41 42L20 55z" fill="#8d97ad" />
    {:else if h === 1}<path d="M13 6H41L53 18V58H13z" fill="#f3f5fb" /><path d="M41 6L53 18H41z" fill="#c4cce0" /><path d="M20 26H46M20 34H46M20 42H46M20 50H36" stroke="#8fa3e8" stroke-width="2.6" stroke-linecap="round" />
    {:else}<path d="M19 5L38 38L33 41L16 13z" fill="#dfe4f0" /><path d="M45 5L26 38L31 41L48 13z" fill="#b8c1d4" /><circle cx="22" cy="48" r="8.5" fill="none" stroke="#ff7a6b" stroke-width="5" /><circle cx="42" cy="48" r="8.5" fill="none" stroke="#ff7a6b" stroke-width="5" /><circle cx="32" cy="33" r="2.4" fill="#5a6379" />{/if}
  </svg>
{/snippet}

<div class="table">
  <div class="arena">
    {#each [left, 1 - left] as p, side (p)}
      {@const won = mine === null && !!last && winner(last) === p}
      <div class="side" style:--c="var(--p{p})">
        <div class="spot" class:won class:right={side === 1}>
          {#if mine !== null}
            {#if p === me}<span class="in" role="img" aria-label="You: {HANDS[mine]}">{@render hand(mine)}</span>{:else}<b class="wait">?</b>{/if}
          {:else if last}
            {#key s.rounds.length}
              <b class="shake" aria-hidden="true">?</b>
              <span class="show" role="img" aria-label="{names[p]}: {HANDS[last[p]]}">{@render hand(last[p])}</span>
            {/key}
          {:else}<b>?</b>{/if}
        </div>
        <span class="name">{names[p]}</span>
        <span class="pips" role="img" aria-label="{score(s)[p]} of {s.to}">{#each { length: s.to } as _, i (i)}<i class:got={i < score(s)[p]}></i>{/each}</span>
      </div>
    {/each}
  </div>
  {#key s.rounds.length}<p class="told" class:late={mine === null && last} role="status">{told}</p>{/key}
  {#if me >= 0 && !over}
    <div class="choose" role="group" aria-label="Choose">
      {#each HANDS as name, h (name)}
        <button class:mine={mine === h} disabled={!turn} onclick={() => play(h)}>{@render hand(h)}<span>{name}</span></button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .table { display: flex; flex-direction: column; align-items: center; gap: min(18px, 3cqh); width: 100cqw; }
  .arena { display: flex; justify-content: center; gap: min(40px, 6cqw); }
  .side { display: flex; flex-direction: column; align-items: center; gap: 6px; --size: min(170px, 38cqw, 34cqh); }
  .spot { display: grid; place-items: center; width: var(--size); height: var(--size); border-radius: 24px; background: var(--panel); border: 3px solid color-mix(in srgb, var(--c) 45%, var(--panel)); }
  .spot > * { grid-area: 1 / 1; width: 64%; }
  .spot b { font-size: calc(var(--size) * 0.42); text-align: center; color: var(--muted); }
  .spot.right svg { transform: scaleX(-1); }
  .won { border-color: var(--c); animation: win 1.4s ease; }
  svg { display: block; width: 100%; }
  .name { font-size: 14px; border-bottom: 2px solid var(--c); max-width: var(--size); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pips { display: flex; gap: 6px; }
  .pips i { width: 11px; height: 11px; border-radius: 50%; background: var(--panel2); }
  .pips .got { background: var(--c); }
  .told { margin: 0; min-height: 1.45em; font-size: 15px; font-weight: 600; text-align: center; }
  .choose { display: flex; gap: 12px; }
  .choose button { display: flex; flex-direction: column; align-items: center; gap: 6px; width: min(112px, 29cqw); padding: 12px 8px 9px; background: var(--panel2); border: 2px solid var(--line); border-radius: 16px; font-weight: 600; touch-action: manipulation;
    transition: transform 120ms ease, border-color 120ms ease; }
  .choose svg { width: min(56px, 11cqh); }
  .choose button:not(:disabled):hover { border-color: var(--accent); transform: translateY(-3px); }
  .choose button:disabled { cursor: default; opacity: 0.45; }
  .choose .mine:disabled { opacity: 1; border-color: var(--ok); }
  .in { animation: pop 240ms ease; }
  .wait { animation: think 0.8s ease infinite alternate; }
  /* Three shakes, then both hands at once. */
  .spot .shake { opacity: 0; animation: shake 1.2s linear; }
  .show { animation: show 1.4s ease; }
  .late { animation: late 1.5s linear; }
  @keyframes pop { from { transform: scale(0.6); opacity: 0; } }
  @keyframes think { to { opacity: 0.35; } }
  @keyframes shake { 0%, 24%, 48%, 72% { transform: translateY(0); opacity: 1; } 12%, 36%, 60% { transform: translateY(-20%) rotate(-7deg); opacity: 1; } 76%, 100% { opacity: 0; } }
  @keyframes show { 0%, 64% { opacity: 0; transform: scale(0.5); } 80% { opacity: 1; transform: scale(1.15); } }
  @keyframes late { 0%, 75% { opacity: 0; } }
  @keyframes win { 0%, 70% { border-color: color-mix(in srgb, var(--c) 45%, var(--panel)); transform: none; } 85% { transform: scale(1.05); } }
</style>
