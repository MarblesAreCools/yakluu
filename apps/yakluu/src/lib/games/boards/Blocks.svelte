<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { BoardProps } from "../board";
  import { onKeys, Room } from "../room.svelte";
  import type { Rounds } from "../rules/rounds";
  import { at, begin, drop, fall, H, hold, lowest, move, pace, sent, shape, turn as rotate, upcoming, W, type Pile, type Step } from "../sim/blocks";
  import Lobby from "./Lobby.svelte";

  let { s, me, names, start, over, play, live }: BoardProps<Rounds, number> = $props();
  const seedOf = (n: number) => (start.seed + n * 7919) | 0;
  // svelte-ignore state_referenced_locally
  let g = $state.raw<Pile>(begin(seedOf(s.n)));
  /** The others' boards, as they last sent them. */
  let theirs = $state<Record<number, string>>({});
  let canvas: HTMLCanvasElement | undefined = $state();
  const others = $derived(names.flatMap((_, i) => (i === me ? [] : [i])));
  // svelte-ignore state_referenced_locally
  const room = new Room(live, me, names.length, (seat, note) => {
    if (note.k === "b" && typeof note.b === "string" && note.b.length === W * H) theirs[seat] = note.b;
    else if (note.k === "g" && note.to === me && note.n === room.round && Number.isInteger(note.rows) && note.rows > 0 && note.rows <= 4) g = { ...g, due: Math.min(20, g.due + note.rows) };
  });
  onDestroy(() => room.close());
  const isOut = (i: number) => room.out[i] === room.round;
  const playing = $derived(room.round >= 0 && room.count === 0 && me >= 0 && !g.out);

  $effect(() => {
    const n = room.round;
    if (n >= 0) untrack(() => {
      g = begin(seedOf(n));
      theirs = {};
      wait = LOCK_MS;
      share();
    });
  });
  const share = () => room.send({ k: "b", b: g.cells.join("") });

  // Falling. A piece that lies on something has a moment before it's fixed there.
  const LOCK_MS = 450;
  let wait = LOCK_MS;
  let resets = 0;
  let soft = false;
  $effect(() => {
    if (!playing) return;
    let last = performance.now();
    let since = 0;
    const t = setInterval(() => {
      const now = performance.now();
      // After a pause (the window was hidden) it goes on from where it was, quickly.
      let left = Math.min(now - last, 3000);
      last = now;
      while (left > 0 && !g.out) {
        const dt = Math.min(left, 16);
        left -= dt;
        if (lowest(g) === g) {
          since = 0;
          wait -= dt;
          if (wait <= 0) landed(fall(g));
        } else {
          since += dt;
          if (since >= (soft ? 45 : pace(g))) {
            since = 0;
            g = fall(g).g;
          }
        }
      }
    }, 16);
    return () => clearInterval(t);
  });

  function landed(r: Step) {
    g = r.g;
    wait = LOCK_MS;
    resets = 0;
    soft = false;
    const rows = sent(r.lines);
    // To the next one who's still in.
    const to = [...names.keys()].map((i) => (me + 1 + i) % names.length).find((i) => i !== me && !isOut(i));
    if (rows && to !== undefined) room.send({ k: "g", n: room.round, to, rows });
    share();
    if (g.out) room.setOut(room.round);
  }

  function act(what: "left" | "right" | "turn" | "back" | "drop" | "hold") {
    if (!playing) return;
    if (what === "drop") return landed(drop(g));
    const next = what === "left" ? move(g, -1) : what === "right" ? move(g, 1) : what === "hold" ? hold(g) : rotate(g, what === "turn" ? 1 : -1);
    if (next === g) return;
    g = next;
    if (g.out) landed({ g, landed: false, lines: 0 });
    else if (resets++ < 14) wait = LOCK_MS;
  }

  // Seat 0 writes down who's left.
  $effect(() => {
    const n = room.round;
    if (n < 0 || me !== 0 || room.count > 0) return;
    const left = names.flatMap((_, i) => (room.out[i] === n ? [] : [i]));
    if (left.length <= 1) untrack(() => room.won(left[0] ?? -1, play));
  });
  // svelte-ignore state_referenced_locally
  let n = s.n;
  $effect(() => {
    if (s.n === n) return;
    n = s.n;
    untrack(() => room.over(n));
  });

  // Keys and buttons: left and right repeat while held.
  let again: ReturnType<typeof setTimeout> | undefined;
  function press(what: "left" | "right" | "turn" | "back" | "drop" | "hold" | "down") {
    clearTimeout(again);
    if (what === "down") {
      soft = true;
      return;
    }
    act(what);
    if (what !== "left" && what !== "right") return;
    const rep = () => {
      act(what);
      again = setTimeout(rep, 45);
    };
    again = setTimeout(rep, 170);
  }
  function release() {
    clearTimeout(again);
    soft = false;
  }
  onDestroy(release);
  $effect(() => {
    if (!playing) release();
  });
  const KEYS: Record<string, Parameters<typeof press>[0]> = { ArrowLeft: "left", ArrowRight: "right", ArrowUp: "turn", KeyX: "turn", KeyZ: "back", Space: "drop", ArrowDown: "down", KeyC: "hold", ShiftLeft: "hold" };
  $effect(() => onKeys((e, down) => {
    const k = KEYS[e.code];
    if (!k || (down && !playing)) return false;
    if (!down) release();
    else if (!e.repeat) press(k);
    return true;
  }));

  const COLORS = ["", "#5cc8f2", "#f4cf4e", "#b58bff", "#59d98c", "#ff6f7d", "#6d8cff", "#ff9d55", "#69718a"];
  $effect(() => {
    if (!canvas) return;
    const px = (canvas.width = Math.round(canvas.clientWidth * devicePixelRatio)) / W;
    canvas.height = px * H;
    const c = canvas.getContext("2d")!;
    const cell = (x: number, y: number, color: string, alpha = 1) => {
      c.globalAlpha = alpha;
      c.fillStyle = color;
      c.beginPath();
      c.roundRect(x * px + px * 0.05, y * px + px * 0.05, px * 0.9, px * 0.9, px * 0.2);
      c.fill();
      c.globalAlpha = alpha * 0.28;
      c.fillStyle = "#fff";
      c.beginPath();
      c.roundRect(x * px + px * 0.16, y * px + px * 0.13, px * 0.68, px * 0.2, px * 0.1);
      c.fill();
    };
    const cells = me >= 0 ? g.cells : [...(theirs[0] ?? "")].map(Number);
    cells.forEach((v, i) => v && cell(i % W, Math.floor(i / W), COLORS[v], g.out && me >= 0 ? 0.4 : 1));
    if (me < 0 || g.out) return;
    for (const [x, y] of at(lowest(g))) cell(x, y, COLORS[g.piece + 1], 0.2);
    for (const [x, y] of at(g)) cell(x, y, COLORS[g.piece + 1]);
  });
</script>

{#snippet piece(p: number | null)}
  <svg viewBox="-0.2 -0.2 4.4 2.4" aria-hidden="true">{#if p !== null}{#each shape(p, 0) as [x, y], i (i)}<rect x={x + (p === 1 ? 1 : p === 0 ? 0 : 0.5)} y={p === 0 ? 0.5 : y} width="0.9" height="0.9" rx="0.2" fill={COLORS[p + 1]} />{/each}{/if}</svg>
{/snippet}

<div class="wrap" class:touch={me >= 0}>
  <div class="main">
    <div class="field">
      <canvas bind:this={canvas} aria-label="Your board"></canvas>
      {#if g.due}<div class="due" style:height="{Math.min(20, g.due) * 5}%" title="Rows on their way"></div>{/if}
      <Lobby {room} {s} {me} {names} {over} how="Clear two or more lines at once and they get rows from below. Arrows move and turn, space drops, C keeps one for later." />
    </div>
    <div class="side">
      {#if me >= 0}
        <div class="box"><span>Next</span>{#each upcoming(g, 3) as p, i (i)}{@render piece(p)}{/each}</div>
        <button class="box" onclick={() => act("hold")} aria-label="Keep this one for later"><span>Kept</span>{@render piece(g.held)}</button>
      {/if}
      <div class="others">
        {#each others as i (i)}
          <div class="mini" class:out={room.round >= 0 && isOut(i)}>
            <svg viewBox="0 0 {W} {H}" role="img" aria-label="{names[i]}'s board">
              {#each [...(theirs[i] ?? "")] as v, k (k)}{#if v !== "0"}<rect x={k % W} y={Math.floor(k / W)} width="0.94" height="0.94" fill={COLORS[Number(v)] ?? COLORS[8]} />{/if}{/each}
            </svg>
            <span style:color="var(--p{i})">{names[i]}</span>
          </div>
        {/each}
      </div>
    </div>
  </div>
  {#if me >= 0}
    <div class="pad">
      {#each [["left", "Left", "◀"], ["right", "Right", "▶"], ["down", "Faster", "▼"], ["turn", "Turn", "↻"], ["drop", "Drop", "⤓"]] as const as [k, name, sign] (k)}
        <button aria-label={name} onpointerdown={(e) => { e.preventDefault(); press(k); }} onpointerup={release} onpointercancel={release} onpointerleave={release}>{sign}</button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .wrap { --h: min(100cqh - 24px, (100cqw - 140px) * 2, 640px); display: flex; flex-direction: column; gap: 10px; }
  .main { display: flex; gap: 12px; justify-content: center; }
  .field { position: relative; height: var(--h); aspect-ratio: 1 / 2; background: #10131b; border: 1px solid var(--line); border-radius: 10px; overflow: hidden; flex: none; }
  canvas { display: block; width: 100%; height: 100%; }
  .due { position: absolute; left: 0; bottom: 0; width: 5px; background: var(--bad); transition: height 160ms ease; }
  .side { display: flex; flex-direction: column; gap: 10px; width: 104px; min-height: 0; }
  .box { background: var(--panel); border: 0; border-radius: 12px; padding: 8px 14px; display: flex; flex-direction: column; gap: 7px; font-size: 12px; color: var(--muted); text-align: left; }
  .box svg { width: 100%; height: auto; display: block; }
  .others { display: flex; flex-direction: column; gap: 10px; min-height: 0; }
  .mini { font-size: 12px; text-align: center; }
  .mini svg { display: block; width: 100%; max-height: 24cqh; background: #10131b; border: 1px solid var(--line); border-radius: 7px; }
  .mini.out { opacity: 0.4; }
  .pad { display: none; grid-template-columns: repeat(5, 1fr); gap: 6px; }
  .pad button { min-height: 54px; font-size: 21px; background: var(--panel2); border: 1px solid var(--line); border-radius: 14px; color: var(--text); touch-action: none; -webkit-user-select: none; user-select: none; }
  .pad button:active { background: var(--hover); }
  @media (pointer: coarse) {
    .touch { --h: min(100cqh - 88px, (100cqw - 140px) * 2, 640px); }
    .touch .pad { display: grid; }
  }
</style>
