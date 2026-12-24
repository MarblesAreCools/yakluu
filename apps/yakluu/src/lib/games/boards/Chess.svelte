<script lang="ts" module>
  // Drawn here: the letters for them look different on every system. Each has its shape, and lines on top.
  const FOOT = "M12 43.5v-2.5a3 3 0 0 1 3-3h18a3 3 0 0 1 3 3v2.5z";
  const ball = (x: number, y: number, r: number) => `M${x - r} ${y}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0z`;
  const ART: Record<string, [string, string[], string]> = {
    p: ["pawn", ["M20.5 23c0 6-1.5 10.5-5 15h17c-3.5-4.5-5-9-5-15z", ball(24, 14.5, 6.5), "M18 21h12a1.5 1.5 0 0 1 0 3.5H18a1.5 1.5 0 0 1 0-3.5z", FOOT], ""],
    r: ["rook", ["M17.5 19h13l1.5 19H16z", "M12.5 7h6v4h3V7h5v4h3V7h6v8.5L31 20H17l-4.5-4.5z", FOOT], "M17 24h14"],
    n: ["knight", ["M34 38c2.5-14-.5-25-12-28l-3.5-4.5-1 6c-2.5 1.8-4 4.5-5 7.5L8 25.5c-1 1.8-.3 3.7 1.3 4.7 1.7 1 3.2.8 4.5-.4l2.7-2.3c2.7.5 5-.1 7-1.5-.5 4.5-7.5 6-8 12z", FOOT], "M17.8 17h.01M10.8 26.5h.01M27.5 15.5c3.5 4 4.5 10 3.8 17"],
    b: ["bishop", ["M20.5 30c0 4-1.5 6.5-5 8h17c-3.5-1.5-5-4-5-8z", "M24 9c-5 4-8.5 8.5-8.5 13 0 2.8 1.3 5 3.5 6.5h10c2.2-1.5 3.5-3.7 3.5-6.5 0-4.5-3.5-9-8.5-13z", ball(24, 6.8, 2.8), "M18 28h12a1.5 1.5 0 0 1 0 3.5H18a1.5 1.5 0 0 1 0-3.5z", FOOT], "M27.5 14.5l-5 6.5"],
    q: ["queen", ["M14.5 30c1.5 3 1 6-1 8h21c-2-2-2.5-5-1-8z", "M8.5 13.5L14 31h20l5.5-17.5-8 7.5-1.5-12L24 20 18 9l-1.5 12z", ball(8, 12, 2.5), ball(17.5, 7.5, 2.5), ball(30.5, 7.5, 2.5), ball(40, 12, 2.5), FOOT], "M15.5 34.2c5-1 12-1 17 0"],
    k: ["king", ["M22.3 3.5h3.4v3h3v3.4h-3V15h-3.4V9.9h-3V6.5h3z", "M14.5 30c1.5 3 1 6-1 8h21c-2-2-2.5-5-1-8z", "M24 18c-2.5-5.5-15.5-6-15.5 3 0 4 3 7 5.5 10h20c2.5-3 5.5-6 5.5-10 0-9-13-8.5-15.5-3z", FOOT], "M24 18v9M15.5 34.2c5-1 12-1 17 0"],
  };
  const WORTH = "qrbnp";
</script>

<script lang="ts">
  import type { BoardProps } from "../board";
  import { inCheck, kingOf, legal, owner, square, type Chess, type ChessMove, type Piece } from "../rules/chess";

  let { s, me, names, turn, play }: BoardProps<Chess, ChessMove> = $props();
  let picked = $state(-1);
  /** A pawn is about to get to the last row: into what? */
  let becoming = $state<[number, number] | null>(null);
  const cells = $derived(me === 1 ? [...s.cells].map((_, i) => 63 - i) : [...s.cells].map((_, i) => i));
  const moves = $derived(turn ? legal(s) : []);
  const to = $derived(moves.filter((m) => m[0] === picked).map((m) => m[1]));
  const check = $derived(inCheck(s, s.next) ? kingOf(s, s.next) : -1);
  const top = $derived(me === 1 ? 0 : 1);
  const named = (c: string) => `${owner(c) ? "black" : "white"} ${ART[c.toLowerCase()][0]}`;
  const label = (i: number) =>
    [square(i), s.cells[i] === "." ? "" : named(s.cells[i]), i === check ? "in check" : "", to.includes(i) ? "you can go here" : ""].filter(Boolean).join(", ");
  /** What a seat took, the best first. */
  const taken = (seat: number) => [...s.taken].filter((c) => owner(c) === 1 - seat).sort((a, b) => WORTH.indexOf(a.toLowerCase()) - WORTH.indexOf(b.toLowerCase()));

  function tap(i: number) {
    if (!to.includes(i)) return void (picked = picked === i || owner(s.cells[i]) !== me ? -1 : i);
    if (moves.some((m) => m[0] === picked && m[1] === i && m.length > 2)) becoming = [picked, i];
    else send([picked, i]);
  }
  function send(m: ChessMove) {
    picked = -1;
    becoming = null;
    void play(m);
  }
  /** How far a piece came, in squares as I see them. */
  const came = (axis: (i: number) => number) => (axis(s.last[0]) - axis(s.last[1])) * (me === 1 ? -1 : 1);
</script>

{#snippet piece(c: string)}
  {@const [, shapes, lines] = ART[c.toLowerCase()]}
  <svg viewBox="0 0 48 48" class="piece" class:black={owner(c) === 1} aria-hidden="true">
    {#each shapes as d (d)}<path {d} />{/each}
    {#if lines}<path class="lines" d={lines} />{/if}
  </svg>
{/snippet}

{#snippet strip(seat: number)}
  <div class="strip" class:top={seat === top}>
    {#if check !== -1 && s.next === seat}<b class="check">{s.end === "mate" ? "Checkmate" : "Check"}</b>{/if}
    <div class="took" role="img" aria-label="{names[seat]} took: {taken(seat).map((c) => named(c)).join(', ') || 'nothing yet'}">
      {#each taken(seat) as c, i (i)}{@render piece(c)}{/each}
    </div>
  </div>
{/snippet}

<div class="table">
  {@render strip(top)}
  <div class="board" role="group" aria-label="Board">
    {#each cells as i, k (i)}
      {@const c = s.cells[i]}
      <button class="sq" class:dark={((i >> 3) + i) % 2 === 1} class:last={s.last.includes(i)} class:picked={picked === i} class:to={to.includes(i)} class:full={c !== "."} class:danger={i === check}
        disabled={!turn} aria-label={label(i)} onclick={() => tap(i)}>
        {#if k % 8 === 0}<i class="row">{square(i)[1]}</i>{/if}
        {#if k > 55}<i class="col">{square(i)[0]}</i>{/if}
        {#key c}
          {#if c !== "."}<span class:moved={s.last[1] === i} style:--x={came((n) => n % 8)} style:--y={came((n) => n >> 3)}>{@render piece(c)}</span>{/if}
        {/key}
      </button>
    {/each}
    {#if becoming && turn}
      {@const m = becoming}
      <div class="ask" role="group" aria-label="What should the pawn become?">
        <b>What should the pawn become?</b>
        <div>
          {#each ["q", "r", "b", "n"] as const as q (q)}
            <button aria-label={ART[q][0]} onclick={() => send([m[0], m[1], q])}>{@render piece(me === 0 ? q.toUpperCase() : q)}</button>
          {/each}
        </div>
        <button class="btn" onclick={() => (becoming = null)}>Cancel</button>
      </div>
    {/if}
  </div>
  {@render strip(1 - top)}
</div>

<style>
  .table { --size: min(100cqh - 4px, 100cqw - 164px, 760px); display: grid; grid-template-columns: var(--size) 148px; grid-template-rows: 1fr 1fr; gap: 0 14px; }
  .board { position: relative; grid-column: 1; grid-row: 1 / 3; width: var(--size); height: var(--size); display: grid; grid-template-columns: repeat(8, 1fr); grid-template-rows: repeat(8, 1fr); border-radius: 10px; overflow: hidden; }
  .strip { grid-column: 2; display: flex; flex-direction: column-reverse; justify-content: flex-start; gap: 8px; min-height: 0; }
  .strip.top { flex-direction: column; }
  .took { display: flex; flex-wrap: wrap; align-content: flex-start; }
  .took .piece { width: 26px; height: 26px; margin-right: -7px; }
  .check { align-self: flex-start; background: var(--bad); color: #fff; border-radius: 999px; padding: 2px 12px; font-size: 13px; }
  .sq { position: relative; display: block; min-width: 0; min-height: 0; padding: 0; border: 0; background: #dbe0ee; color: #6f82b3; touch-action: manipulation; }
  .sq.dark { background: #7f92c2; color: #dbe0ee; }
  .sq:disabled { cursor: default; }
  .sq:focus-visible { outline-offset: -3px; outline-color: #1d2f7a; }
  .sq.last { background: #e8dc8e; }
  .sq.last.dark { background: #c9b95c; }
  .sq.danger { background: radial-gradient(circle, #ff5c58 25%, #ee8f8d 80%); }
  .sq.picked { background: #6fd0a0; }
  .sq span { position: absolute; inset: 2%; z-index: 1; pointer-events: none; }
  .sq span.moved { z-index: 2; animation: come 200ms ease-out; }
  .sq.to::after { content: ""; position: absolute; inset: 34%; border-radius: 50%; background: rgba(20, 90, 55, 0.55); }
  .sq.to.full::after { inset: 3%; background: none; border: clamp(3px, 0.7cqmin, 6px) solid rgba(20, 90, 55, 0.65); }
  @media (hover: hover) { .sq.to:hover { background: #8fdcb6; } }
  .sq i { position: absolute; z-index: 1; font: 600 clamp(8px, 2cqmin, 12px) / 1 system-ui, sans-serif; pointer-events: none; }
  .row { left: 4%; top: 4%; }
  .col { right: 5%; bottom: 4%; }
  .piece { display: block; width: 100%; height: 100%; fill: #fffdf5; stroke: #2a2d3b; stroke-width: 1.7; stroke-linejoin: round; stroke-linecap: round; }
  .piece .lines { fill: none; }
  .piece.black { fill: #343847; stroke: #11131a; }
  .piece.black .lines { stroke: #b9c0d6; }
  .took .piece.black { stroke: #a0a7b6; fill: #20232d; }
  .ask { position: absolute; inset: 0; z-index: 3; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px; background: rgba(18, 20, 25, 0.93); }
  .ask div { display: flex; gap: 8px; }
  .ask div button { width: 68px; height: 68px; padding: 6px; background: #7f92c2; border: 0; border-radius: 12px; }
  .ask div button:hover { background: #6fd0a0; }
  @keyframes come { from { transform: translate(calc(var(--x) * 104%), calc(var(--y) * 104%)); } }
  @container (max-aspect-ratio: 4 / 3) {
    .table { --size: min(100cqw, 100cqh - 76px); grid-template: 30px var(--size) 30px / var(--size); gap: 6px; }
    .board, .strip { grid-column: 1; grid-row: auto; }
    .strip, .strip.top { flex-direction: row; align-items: center; }
    .took { flex-wrap: nowrap; }
    .took .piece { width: 24px; height: 24px; }
    .check { align-self: center; }
  }
</style>
