<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { BoardProps } from "../board";
  import { onKeys, Room } from "../room.svelte";
  import type { Rounds } from "../rules/rounds";
  import { begin, over as ended, pace, pack, SIZE, step, tick, unpack, winner, type Dir, type Field } from "../sim/snake";
  import Lobby from "./Lobby.svelte";

  let { s, me, names, start, over, play, live }: BoardProps<Rounds, number> = $props();
  const players = $derived(names.length);
  const seedOf = (n: number) => (start.seed + n * 7919) | 0;
  // svelte-ignore state_referenced_locally
  let g = $state.raw<Field>(begin(seedOf(s.n), names.length));
  /** Seat 0: the turns each player asked for and hasn't had yet. */
  let asked: Dir[][] = [];
  // svelte-ignore state_referenced_locally
  const room = new Room(live, me, names.length, (seat, note) => {
    if (note.k === "d" && me === 0) ask(seat, note.d);
    else if (note.k === "f" && seat === 0) g = unpack(note.f) ?? g;
  });
  onDestroy(() => room.close());

  /** Two at most wait, so a quick double turn works and holding a key doesn't pile up. */
  function ask(seat: number, d: unknown) {
    if (![0, 1, 2, 3].includes(d as number)) return;
    const q = (asked[seat] ??= []);
    if (q.length < 2 && q.at(-1) !== d) q.push(d as Dir);
  }
  function go(d: Dir) {
    if (room.round < 0 || me < 0) return;
    if (me === 0) ask(0, d);
    else room.send({ k: "d", d });
  }

  // A new round: everyone sees the start; seat 0 runs it once the count is down.
  $effect(() => {
    const n = room.round;
    if (n < 0) return;
    untrack(() => {
      g = begin(seedOf(n), players);
      asked = [];
    });
  });
  $effect(() => {
    const n = room.round;
    if (n < 0 || room.count > 0 || me !== 0) return;
    let t: ReturnType<typeof setTimeout>;
    const next = () => {
      // One who asks to go back into themselves doesn't lose the turn after it.
      g = tick(g, g.snakes.map((x, i) => {
        let d = asked[i]?.shift() ?? null;
        if (d !== null && (d === x.dir || (d + 2) % 4 === x.dir)) d = asked[i].shift() ?? null;
        return d;
      }));
      room.send({ k: "f", f: pack(g) });
      if (ended(g)) room.won(winner(g), play);
      else t = setTimeout(next, pace(g.t));
    };
    t = setTimeout(next, untrack(() => pace(g.t)));
    return () => clearTimeout(t);
  });
  // The round was written down.
  // svelte-ignore state_referenced_locally
  let n = s.n;
  $effect(() => {
    if (s.n === n) return;
    n = s.n;
    untrack(() => room.over(n));
  });

  const KEYS: Record<string, Dir> = { ArrowUp: 0, KeyW: 0, ArrowRight: 1, KeyD: 1, ArrowDown: 2, KeyS: 2, ArrowLeft: 3, KeyA: 3 };
  $effect(() => onKeys((e, down) => {
    const d = KEYS[e.code];
    if (d === undefined || room.round < 0) return false;
    if (down && !e.repeat) go(d);
    return true;
  }));
  let from: [number, number] | null = null;
  function swipe(e: PointerEvent) {
    if (!from) return;
    const [dx, dy] = [e.clientX - from[0], e.clientY - from[1]];
    if (Math.max(Math.abs(dx), Math.abs(dy)) < 18) return;
    go(Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? 1 : 3) : dy > 0 ? 2 : 0);
    from = [e.clientX, e.clientY];
  }
  const line = (b: [number, number][]) => b.map(([x, y]) => `${x + 0.5},${y + 0.5}`).join(" ");
</script>

<div class="wrap">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="field" onpointerdown={(e) => (from = [e.clientX, e.clientY])} onpointermove={swipe} onpointerup={() => (from = null)} onpointercancel={() => (from = null)}>
    <svg viewBox="0 0 {SIZE} {SIZE}" role="img" aria-label="Snakes">
      {#each g.food as [x, y], i (i)}<circle class="food" cx={x + 0.5} cy={y + 0.5} r="0.36" />{/each}
      {#each g.snakes as k, i (i)}
        {@const eye = step([0, 0], k.dir)}
        <g class:dead={!k.alive} style:--c="var(--p{i})">
          <polyline points={line(k.body)} />
          <circle class="eye" cx={k.body[0][0] + 0.5 + eye[0] * 0.12} cy={k.body[0][1] + 0.5 + eye[1] * 0.12} r="0.17" />
        </g>
      {/each}
    </svg>
    <Lobby {room} {s} {me} {names} {over} how="Eat to grow. Walls and snakes end it. Arrow keys, or swipe." />
  </div>
  {#if me >= 0}
    <div class="pad">
      {#each [[0, "Up", "▲"], [3, "Left", "◀"], [2, "Down", "▼"], [1, "Right", "▶"]] as [d, name, sign] (d)}
        <button class="k{d}" aria-label={String(name)} onpointerdown={(e) => { e.preventDefault(); go(d as Dir); }}>{sign}</button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .wrap { display: flex; flex-direction: column; align-items: center; gap: 10px; }
  .field { position: relative; width: min(100cqw - 24px, 100cqh - 24px, 620px); aspect-ratio: 1; background: #10151a; border: 1px solid var(--line); border-radius: 14px; overflow: hidden; touch-action: none;
    background-image: linear-gradient(45deg, rgba(255, 255, 255, 0.022) 25%, transparent 25% 75%, rgba(255, 255, 255, 0.022) 75%), linear-gradient(45deg, rgba(255, 255, 255, 0.022) 25%, transparent 25% 75%, rgba(255, 255, 255, 0.022) 75%);
    background-size: calc(200% / 22) calc(200% / 22); background-position: 0 0, calc(100% / 21) calc(100% / 21); }
  svg { display: block; width: 100%; height: 100%; }
  polyline { fill: none; stroke: var(--c); stroke-width: 0.8; stroke-linecap: round; stroke-linejoin: round; }
  .dead { opacity: 0.35; }
  .eye { fill: #10131a; }
  .food { fill: #ffd257; animation: pop 200ms ease-out; }
  @keyframes pop { from { r: 0; } }
  .pad { display: none; grid-template: "l u r" "l d r" / 1fr 1fr 1fr; gap: 6px; }
  .pad button { background: var(--panel2); border: 1px solid var(--line); border-radius: 13px; font-size: 18px; min-height: 48px; min-width: 88px; touch-action: none; color: var(--muted); }
  .pad button:active { background: var(--hover); color: var(--text); }
  .k0 { grid-area: u; } .k1 { grid-area: r; } .k2 { grid-area: d; } .k3 { grid-area: l; }
  @media (pointer: coarse) {
    .field { width: min(100cqw - 24px, 100cqh - 136px); }
    .pad { display: grid; }
  }
</style>
