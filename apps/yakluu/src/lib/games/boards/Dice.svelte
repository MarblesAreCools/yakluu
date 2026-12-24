<script lang="ts">
  import type { BoardProps } from "../board";
  import { bonus, BONUS, BONUS_FROM, BOXES, FIVE, points, ROLLS, upper, type Dice, type DiceMove } from "../rules/dice";

  let { s, me, names, turn, over, play }: BoardProps<Dice, DiceMove> = $props();
  let hold = $state<number[]>([]);
  /** The box I'm about to write in, or -1. */
  let pick = $state(-1);

  const HALVES = [[0, 1, 2, 3, 4, 5], [6, 7, 8, 9, 10, 11, 12]];
  // Which of the nine spots each number has.
  const PIPS = [[], [4], [2, 6], [2, 4, 6], [0, 2, 6, 8], [0, 2, 4, 6, 8], [0, 2, 3, 5, 6, 8]];
  const canHold = $derived(turn && s.rolls > 0 && s.rolls < ROLLS);
  const open = (box: number) => turn && s.rolls > 0 && s.sheets[me][box] === null;
  const gives = (box: number) => points(s.dice, box, s.sheets[me]);
  const cell = (p: number, box: number) => (s.sheets[p][box] === null ? "" : box === FIVE && s.extra[p] ? `${50 + s.extra[p] * 100}` : `${s.sheets[p][box]}`);
  const told = $derived.by(() => {
    if (turn && s.rolls === ROLLS) return "Now pick a box to write in.";
    if (turn && s.rolls) return "Tap the dice you want to keep.";
    const { seat, box, points } = s.last;
    return seat === -1 ? "" : `${names[seat]} wrote ${points} in ${BOXES[box]}.`;
  });

  const toggle = (i: number) => (hold = hold.includes(i) ? hold.filter((x) => x !== i) : [...hold, i]);
  async function roll() {
    if (await play({ hold: s.rolls ? hold : [] })) pick = -1;
  }
  async function write(box: number) {
    if (await play({ box })) {
      hold = [];
      pick = -1;
    }
  }
</script>

{#snippet die(n: number)}<span class="die" class:none={!n}>{#each { length: 9 } as _, i (i)}<i class:pip={PIPS[n].includes(i)}></i>{/each}</span>{/snippet}

<div class="table">
  <div class="top">
    <div class="dice" role="group" aria-label="Dice">
      {#each { length: 5 } as _, i (i)}
        {@const kept = turn && hold.includes(i) && s.rolls > 0}
        <button class="hold" class:kept disabled={!canHold} aria-pressed={kept} aria-label={s.dice.length ? `${s.dice[i]}${kept ? ", kept" : ""}` : "not rolled yet"} onclick={() => toggle(i)}>
          {#key s.held.includes(i) ? 0 : s.count}<span class="turned" style:--i={i}>{@render die(s.dice[i] ?? 0)}</span>{/key}
          <small>{kept ? "keep" : ""}</small>
        </button>
      {/each}
    </div>
    {#if !over}
      <p role="status">{told}</p>
      <!-- Always there, so that the sheet stays where it is. -->
      <div class="do">
        {#if turn && s.rolls < ROLLS}<button class="btn primary" disabled={s.rolls > 0 && hold.length === 5} onclick={roll}>{s.rolls ? `Roll again (${ROLLS - s.rolls} left)` : "Roll the dice"}</button>{/if}
        {#if turn && s.rolls}<button class="btn go" disabled={pick === -1} onclick={() => write(pick)}>{pick === -1 ? "Pick a box" : `Write ${gives(pick)}`}</button>{/if}
      </div>
    {/if}
  </div>

  <div class="sheet" style:--n={names.length}>
    {#each HALVES as boxes, half (half)}
      <div class="half">
        <div class="row head"><span class="label"></span>{#each names as name, p (p)}<span class="who" class:on={s.next === p && !over} style:--c="var(--p{p})">{name}</span>{/each}</div>
        {#each boxes as box (box)}
          <button class="row" class:open={open(box)} class:picked={pick === box && open(box)} disabled={!open(box)} aria-pressed={pick === box}
            aria-label="{BOXES[box]}{open(box) ? `, would give ${gives(box)}` : ''}. {names.map((n, p) => `${n}: ${cell(p, box) || 'open'}`).join(', ')}" onclick={() => (pick === box ? write(box) : (pick = box))}>
            <span class="label">{BOXES[box]}</span>
            {#each names as _, p (p)}
              <span class="cell" class:last={s.last.seat === p && s.last.box === box}>{#if p === me && open(box)}<em class:zero={!gives(box)}>{gives(box)}</em>{:else}{cell(p, box)}{/if}</span>
            {/each}
          </button>
        {/each}
        {#if !half}
          <div class="row sum"><span class="label">+{BONUS} from {BONUS_FROM}</span>{#each s.sheets as sheet, p (p)}<span class="cell">{bonus(sheet) ? `+${BONUS}` : upper(sheet)}</span>{/each}</div>
        {/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .table { width: 100cqw; height: 100cqh; display: grid; grid-template-columns: 250px minmax(0, 560px); justify-content: center; align-items: center; gap: 22px; }
  .top { display: flex; flex-direction: column; align-items: center; gap: 10px; }
  .dice { display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; }
  .hold { width: 70px; background: none; border: 0; padding: 0; touch-action: manipulation; }
  .hold:disabled { cursor: default; }
  .hold small { display: block; height: 16px; line-height: 12px; padding-top: 4px; font-size: 11px; font-weight: 700; color: var(--ok); }
  .turned { display: block; animation: tumble calc(300ms + 70ms * var(--i)) cubic-bezier(0.2, 0.8, 0.3, 1); }
  .die { display: grid; grid-template-columns: repeat(3, 1fr); place-items: center; aspect-ratio: 1; padding: 13%; border-radius: 20%; background: linear-gradient(145deg, #fff, #dfe4f0); box-shadow: 0 3px 0 #98a1b8; }
  .die i { width: 72%; aspect-ratio: 1; border-radius: 50%; }
  .die .pip { background: #20263a; }
  .die.none { background: var(--panel2); box-shadow: inset 0 0 0 2px var(--line); }
  .kept .die { box-shadow: 0 0 0 3px var(--ok); }
  p { margin: 0; min-height: 1.45em; font-size: 13px; color: var(--muted); text-align: center; }
  .do { display: flex; flex-direction: column; gap: 8px; width: 100%; min-height: 42px; }
  .do .btn { min-height: 42px; }

  .sheet { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; }
  .half { display: flex; flex-direction: column; gap: 3px; min-width: 0; }
  .row { display: grid; grid-template-columns: minmax(0, 1fr) repeat(var(--n), minmax(0, min(38px, 150px / var(--n)))); align-items: center; width: 100%; height: min(46px, (100cqh - 60px) / 7); padding: 0; background: var(--panel); border: 1.5px solid transparent;
    border-radius: 8px; text-align: center; font-size: 14px; font-variant-numeric: tabular-nums; touch-action: manipulation; }
  .row:disabled { cursor: default; }
  .label { text-align: left; padding-left: 9px; font-size: 13px; line-height: 1.15; }
  .head { height: 20px; background: none; font-size: 11px; color: var(--muted); }
  .who { overflow: hidden; white-space: nowrap; border-bottom: 2px solid var(--c); margin: 0 2px; }
  .who.on { color: var(--text); font-weight: 700; }
  .sum { background: none; border-color: var(--line); color: var(--muted); }
  .open { border-color: var(--line); background: var(--panel2); }
  .open:hover { border-color: var(--accent); }
  .picked { border-color: var(--ok); background: color-mix(in srgb, var(--ok) 18%, var(--panel2)); }
  .cell { font-weight: 600; }
  .last { color: var(--ok); animation: pop 300ms ease; }
  em { font-style: normal; color: var(--accent); }
  .zero { opacity: 0.5; }
  @keyframes tumble { from { transform: translateY(-34px) rotate(-200deg) scale(0.7); opacity: 0.4; } }
  @keyframes pop { from { scale: 1.6; } }
  @container (max-width: 640px) {
    .table { grid-template-columns: minmax(0, 1fr); grid-template-rows: auto auto; align-content: center; gap: 8px; }
    .top { gap: 5px; }
    .dice { flex-wrap: nowrap; }
    .hold { width: min(54px, 10cqh); }
    .do { flex-direction: row; } .do .btn { flex: 1; }
    .sheet { gap: 8px; }
    .row { grid-template-columns: repeat(var(--n), minmax(0, 1fr)); align-content: center; height: min(48px, (100cqh - 190px) / 7); font-size: 13px; }
    .head { height: 18px; } .head .label { display: none; }
    .label { grid-column: 1 / -1; text-align: center; padding: 0; font-size: 11px; line-height: 1.2; color: var(--muted); }
    .cell { min-height: 1.4em; line-height: 1.4; }
  }
</style>
