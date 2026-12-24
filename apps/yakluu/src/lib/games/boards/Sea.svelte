<script lang="ts">
  import type { BoardProps } from "../board";
  import { CELLS, cellsOf, fits, SHIPS, SIDE, sunk, type Fleet, type Sea, type SeaMove } from "../rules/sea";

  let { s, me, names, turn, over, play, keep }: BoardProps<Sea, SeaMove> = $props();
  const cells = Array.from({ length: CELLS }, (_, i) => i);
  const name = (i: number) => `${"ABCDEFGHIJ"[i % SIDE]}${Math.floor(i / SIDE) + 1}`;

  // Placing: they start out anywhere, and I move the ones I want elsewhere.
  function anywhere(): Fleet {
    for (;;) {
      const f: unknown = SHIPS.map(() => [Math.floor(Math.random() * CELLS), Math.floor(Math.random() * 2)]);
      if (fits(f)) return f;
    }
  }
  // svelte-ignore state_referenced_locally
  const kept = keep.get<Fleet>("fleet");
  let fleet = $state.raw<Fleet>(fits(kept) ? kept : anywhere());
  let picked = $state(0);
  const placed = $derived(fleet.map((at, i) => cellsOf(SHIPS[i], at)!));
  const clash = (i: number) => placed[i].some((c) => placed.some((p, k) => k !== i && p.includes(c)));
  const ready = $derived(fits(fleet));

  function put(next: Fleet) {
    fleet = next;
    if (fits(next)) keep.set("fleet", next);
  }
  /** As near to `at` as it fits on the board. */
  function move(at: number, down: number) {
    const most = SIDE - SHIPS[picked];
    const [x, y] = [at % SIDE, Math.floor(at / SIDE)];
    const top = down ? Math.min(y, most) * SIDE + x : y * SIDE + Math.min(x, most);
    put(fleet.with(picked, [top, down]));
  }
  function tap(c: number) {
    const there = placed.findIndex((p) => p.includes(c));
    if (there === -1) move(c, fleet[picked][1]);
    else if (there === picked) rotate();
    else picked = there;
  }
  const rotate = () => move(fleet[picked][0], 1 - fleet[picked][1]);

  // Shooting.
  const mine = $derived(me === 1 ? 1 : 0);
  /** Theirs first; someone watching sees both alike. */
  const seas = $derived(me < 0 ? [0, 1] : [1 - mine, mine]);
  const big = (seat: number) => me < 0 || !!over || (s.next === me) === (seat !== me);
  /** Who shot last: after a hit the same one goes on. */
  const lastBy = $derived.by(() => {
    const at = s.shots[s.next].at(-1);
    return at !== undefined && s.ships[1 - s.next]?.flat().includes(at) ? s.next : 1 - s.next;
  });
  function told(seat: number): string {
    const at = s.shots[1 - seat].at(-1);
    if (lastBy === seat || at === undefined) return "";
    const ship = s.ships[seat]!.findIndex((x) => x.includes(at));
    return ship === -1 ? "Miss" : sunk(s, seat).includes(ship) ? "Sunk" : "Hit";
  }
</script>

{#snippet ship(at: number[], how: string)}
  {@const down = at[1] - at[0] === SIDE}
  <span class="ship {how}" style:left="{at[0] % SIDE}0%" style:top="{Math.floor(at[0] / SIDE)}0%" style:width="{down ? 10 : at.length * 10}%" style:height="{down ? at.length * 10 : 10}%"></span>
{/snippet}

{#snippet sea(seat: number)}
  {@const gone = sunk(s, seat)}
  {@const shots = s.shots[1 - seat]}
  {@const ships = s.ships[seat]!}
  {@const target = turn && seat !== me}
  {@const said = told(seat)}
  <div class="side" class:big={big(seat)}>
    <div class="info">
      <b class="who" style:--c="var(--p{seat})">{seat === me ? "Your sea" : `${names[seat]}'s sea`}</b>
      <span class="fleet" role="img" aria-label="{SHIPS.length - gone.length} of {SHIPS.length} ships left">
        {#each SHIPS as n, i (i)}<i class:gone={gone.includes(i)} style:width="{n * 6}px"></i>{/each}
      </span>
      {#if said}<span class="said" class:hot={said !== "Miss"}>{said}</span>{/if}
    </div>
    <div class="grid" class:target role="group" aria-label={seat === me ? "Your sea" : `${names[seat]}'s sea`}>
      {#each ships as at, i (i)}
        {#if gone.includes(i)}{@render ship(at, "gone")}{:else if seat === me || over}{@render ship(at, "")}{/if}
      {/each}
      {#each cells as c (c)}
        {@const shot = shots.includes(c)}
        {@const hit = shot && ships.some((x) => x.includes(c))}
        {@const lost = hit && gone.some((i) => ships[i].includes(c))}
        <button class="cell" class:last={shots.at(-1) === c && lastBy !== seat} disabled={!target || shot} aria-label="{name(c)}{lost ? ', sunk' : hit ? ', hit' : shot ? ', miss' : ''}" onclick={() => play(c)}>
          {#if hit}<svg viewBox="0 0 24 24" class="hit" aria-hidden="true"><path d="M12 2l2.5 5 5-2-2 5 5 2.5-5 2 2 5-5-2L12 22l-2.5-4.5-5 2 2-5-5-2 5-2.5-2-5 5 2z" /></svg>{:else if shot}<span class="miss"></span>{/if}
        </button>
      {/each}
    </div>
  </div>
{/snippet}

{#if me >= 0 && !s.ships[me]}
  <div class="place">
    <div class="grid" role="group" aria-label="Your sea">
      {#each placed as at, i (i)}{@render ship(at, clash(i) ? "clash" : picked === i ? "picked" : "")}{/each}
      {#each cells as c (c)}
        {@const i = placed.findIndex((p) => p.includes(c))}
        <button class="cell" disabled={!turn} aria-label="{name(c)}{i === -1 ? '' : `, ship of ${SHIPS[i]}`}" onclick={() => tap(c)}></button>
      {/each}
    </div>
    <div class="how">
      <p class:bad={!ready}>{ready ? "Hide your ships. Tap one, then tap where it should go. Tap it again to turn it." : "Two ships are on top of each other. Move one."}</p>
      <div class="do">
        <button class="btn" onclick={rotate}>Turn it</button>
        <button class="btn" onclick={() => put(anywhere())}>Mix them</button>
        <button class="btn go" disabled={!turn || !ready} onclick={() => play(fleet)}>Ready</button>
      </div>
    </div>
  </div>
{:else if s.ships.includes(null)}
  {#if me >= 0}
    <div class="place">
      <div class="grid" role="img" aria-label="Your sea, with your ships in it">
        {#each s.ships[me]! as at, i (i)}{@render ship(at, "")}{/each}
      </div>
      <div class="how"><p>Your ships are hidden. {names[1 - me]} is still placing theirs.</p></div>
    </div>
  {:else}<p>They're hiding their ships.</p>{/if}
{:else}
  <div class="seas" class:same={me < 0 || over}>
    {#each seas as seat (seat)}{@render sea(seat)}{/each}
  </div>
{/if}

<style>
  .grid { position: relative; flex: none; aspect-ratio: 1; display: grid; grid-template-columns: repeat(10, 1fr); grid-template-rows: repeat(10, 1fr); border-radius: 8px; overflow: hidden; background: #17324f; border: 1px solid #2f5b86;
    background-image: linear-gradient(#2a5077 1px, transparent 1px), linear-gradient(90deg, #2a5077 1px, transparent 1px); background-size: 10% 10%; }
  .cell { position: relative; z-index: 1; display: grid; place-items: center; min-width: 0; min-height: 0; padding: 0; border: 0; background: none; touch-action: manipulation; }
  .cell:disabled { cursor: default; }
  .cell:focus-visible { outline-offset: -2px; }
  .target { border-color: var(--accent); background-color: #1d4268; }
  @media (hover: hover) { .target .cell:not(:disabled):hover { background: rgba(255, 255, 255, 0.22); } }
  .cell.last { box-shadow: inset 0 0 0 2px #fff; border-radius: 4px; }
  .miss { width: 32%; height: 32%; border-radius: 50%; background: #a9c9e8; }
  .hit { width: 84%; fill: #ff6f4e; stroke: #ffd08a; stroke-width: 1.5; }
  .last .miss, .last .hit { animation: splash 300ms ease-out; }
  .ship { position: absolute; padding: 0; background: #93a3bd; border-radius: 999px; background-clip: padding-box; border: clamp(1px, 0.4cqmin, 3px) solid transparent; box-shadow: inset 0 0 0 2px #c6d1e3; }
  .ship.gone { background-color: #6b2730; box-shadow: inset 0 0 0 2px #ef6461; }
  .ship.picked { background-color: #4db98a; box-shadow: inset 0 0 0 3px #d5ffe9; }
  .ship.clash { background-color: #b5483f; box-shadow: inset 0 0 0 2px #ffb3a8; }

  .place { display: flex; align-items: center; gap: 24px; }
  .place .grid { width: min(100cqh - 4px, 100cqw - 264px, 640px); }
  .how { width: 240px; }
  .how p { margin: 0 0 16px; }
  .how .bad { color: var(--warn); }
  .do { display: flex; flex-wrap: wrap; gap: 8px; }
  .do .btn { min-height: 40px; }
  p { color: var(--muted); }

  .seas { --big: min(100cqh - 34px, 60cqw - 12px, 720px); --little: min(100cqw - var(--big) - 24px, var(--big) * 0.62); display: flex; align-items: center; justify-content: center; gap: 24px; }
  .seas.same { --big: min(100cqh - 34px, 50cqw - 12px, 640px); }
  .side { display: flex; flex-direction: column; gap: 6px; }
  .side .grid { width: var(--little); }
  .side.big .grid { width: var(--big); }
  .info { display: flex; align-items: center; flex-wrap: wrap; gap: 4px 10px; min-height: 26px; }
  .who { border-bottom: 2px solid var(--c); max-width: 200px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .fleet { display: flex; gap: 3px; }
  .fleet i { height: 8px; border-radius: 4px; background: #93a3bd; }
  .fleet i.gone { background: var(--bad); opacity: 0.45; }
  .said { background: var(--panel2); border-radius: 999px; padding: 1px 10px; font-size: 12px; font-weight: 600; }
  .said.hot { background: #ff6f4e; color: #2b0d05; }
  @keyframes splash { from { transform: scale(2); opacity: 0; } }
  @container (max-aspect-ratio: 1 / 1) {
    .place { flex-direction: column; gap: 12px; }
    .place .grid { width: min(100cqw, 100cqh - 120px); }
    .how { width: min(100cqw, 420px); text-align: center; }
    .how p { margin-bottom: 10px; }
    .do { justify-content: center; }
    .seas { --big: min(100cqw, 100cqh - 162px); --little: min(100cqh - var(--big) - 40px, 58cqw); flex-direction: column; align-items: stretch; gap: 8px; }
    .seas.same { --big: min(100cqw, 50cqh - 40px); align-items: center; }
    .same .side { align-items: center; }
    .seas:not(.same) .side:not(.big) { flex-direction: row; gap: 12px; }
    .side:not(.big) .info { flex-direction: column; align-items: flex-start; flex-wrap: nowrap; gap: 8px; }
    .seas:not(.same) .side:not(.big) .who { max-width: 38cqw; }
  }
</style>
