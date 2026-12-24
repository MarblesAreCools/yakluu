<script lang="ts">
  import type { BoardProps } from "../board";
  import { moves, owner, type Checkers, type CheckersMove } from "../rules/checkers";

  let { s, me, names, turn, play }: BoardProps<Checkers, CheckersMove> = $props();
  let tapped = $state(-1);
  const cells = $derived([...s.cells].map((_, i) => (me === 1 ? 63 - i : i)));
  const all = $derived(turn ? moves(s) : []);
  const jump = $derived(all.some(([a, b]) => Math.abs(a - b) > 9));
  /** The one that has to go on jumping is picked already. */
  const picked = $derived(s.mid !== -1 ? s.mid : tapped);
  const to = $derived(all.filter((m) => m[0] === picked).map((m) => m[1]));
  const at = $derived(s.path.at(-1) ?? -1);

  function label(i: number): string {
    const c = s.cells[i];
    const where = `Row ${8 - (i >> 3)}, column ${(i % 8) + 1}`;
    if (c === ".") return to.includes(i) ? `${where}, you can go here` : where;
    return `${where}, ${c === c.toUpperCase() ? "king" : "man"}, ${names[owner(c)]}`;
  }
  function tap(i: number) {
    if (!to.includes(i)) return void (tapped = tapped === i ? -1 : i);
    void play([picked, i]);
    tapped = -1;
  }
  /** How far the last piece came, in squares as I see them. */
  const came = (axis: (i: number) => number) => (axis(s.path.at(-2) ?? 0) - axis(at)) * (me === 1 ? -1 : 1);
</script>

<div class="table">
  <div class="board" role="group" aria-label="Board">
    {#each cells as i (i)}
      {@const c = s.cells[i]}
      {#if ((i >> 3) + i) % 2}
        <button class="sq" class:last={s.path.includes(i)} class:to={to.includes(i)} class:picked={turn && picked === i} disabled={!all.some((m) => m[0] === i) && !to.includes(i)} aria-label={label(i)} onclick={() => tap(i)}>
          {#key c}
            {#if c !== "."}
              <span class="man" class:can={all.some((m) => m[0] === i)} class:moved={at === i} style:--c="var(--p{owner(c)})" style:--x={came((n) => n % 8)} style:--y={came((n) => n >> 3)}>
                {#if c === c.toUpperCase()}<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 18.5h16l1.5-10.5-5 3.8L12 5l-4.5 6.8L2.5 8z" /></svg>{/if}
              </span>
            {:else if s.gone.includes(i)}<span class="man gone" style:--c="var(--p{owner(s.cells[at]) === 0 ? 1 : 0})"></span>{/if}
          {/key}
        </button>
      {:else}<span></span>{/if}
    {/each}
  </div>
  <p>{#if jump}{s.mid === -1 ? "You have to jump" : "Jump again"}{/if}</p>
</div>

<style>
  .table { --size: min(100cqw, 100cqh - 32px, 760px); display: grid; justify-items: center; gap: 6px; }
  p { margin: 0; height: 22px; color: var(--warn); font-weight: 600; }
  .board { width: var(--size); height: var(--size); display: grid; grid-template-columns: repeat(8, 1fr); grid-template-rows: repeat(8, 1fr); border-radius: 10px; overflow: hidden; background: #cfd3e0; }
  .sq { position: relative; min-width: 0; min-height: 0; padding: 0; border: 0; background: #3c425a; touch-action: manipulation; }
  .sq:disabled { cursor: default; }
  .sq:focus-visible { outline-offset: -3px; }
  .sq.last { background: #5b6078; }
  .sq.to::after { content: ""; position: absolute; inset: 33%; border-radius: 50%; background: var(--ok); }
  .sq.picked { background: #2f6b54; }
  .man { position: absolute; inset: 11%; z-index: 1; display: grid; place-items: center; border-radius: 50%; background: var(--c); pointer-events: none;
    box-shadow: 0 0.5cqmin 0 color-mix(in srgb, var(--c) 55%, #000), inset 0 0 0 0.9cqmin color-mix(in srgb, var(--c) 80%, #fff), inset 0 0 0 1.5cqmin color-mix(in srgb, var(--c) 78%, #000); }
  .man.can { outline: 3px solid #fff; outline-offset: 1px; }
  .man.moved { z-index: 2; animation: come 220ms ease-out; }
  .man.gone { opacity: 0.22; animation: go 400ms ease-in; }
  svg { width: 56%; fill: #ffe08a; stroke: #4d3a06; stroke-width: 1.3; stroke-linejoin: round; }
  @keyframes come { from { transform: translate(calc(var(--x) * 128%), calc(var(--y) * 128%)); } }
  @keyframes go { from { opacity: 1; } }
</style>
