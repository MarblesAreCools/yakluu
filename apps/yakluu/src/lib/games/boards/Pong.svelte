<script lang="ts">
  import { onDestroy, untrack } from "svelte";
  import type { BoardProps } from "../board";
  import { rng } from "../engine";
  import { onKeys, Room } from "../room.svelte";
  import type { Rounds } from "../rules/rounds";
  import { ballFrom, BAT, bounce, flip, fly, hits, LONG, serve, WIDE, type Ball } from "../sim/pong";
  import Lobby from "./Lobby.svelte";

  let { s, me, names, start, over, play, live }: BoardProps<Rounds, number> = $props();
  let ball = $state.raw<Ball | null>(null);
  let bat = $state((WIDE - BAT) / 2);
  let theirs = $state((WIDE - BAT) / 2);
  let hit = $state(0);
  /** I let it through; seat 0 will write it down. */
  let missed = false;
  /** Hits so far in this point, the serve too, and my last one: said until it's answered. */
  let nth = 0;
  let mine: object | null = null;
  // svelte-ignore state_referenced_locally
  const room = new Room(live, me, 2, (_seat, note) => {
    if (me < 0) return;
    if (note.k === "p" && Number.isFinite(note.x)) theirs = WIDE - BAT - Math.min(WIDE - BAT, Math.max(0, note.x));
    else if (note.k === "b" && note.n === room.round && Number.isInteger(note.c) && note.c > nth && ballFrom(note.b)) {
      ball = ballFrom(note.b);
      nth = note.c;
      mine = null;
      hit++;
    }
  });
  room.quick = true;
  onDestroy(() => room.close());

  // Each point is a round: the next one comes by itself.
  // svelte-ignore state_referenced_locally
  let n = s.n;
  $effect(() => {
    if (s.n === n) return;
    n = s.n;
    untrack(() => {
      const on = room.round >= 0;
      room.over(n);
      ball = null;
      if (on && !over && me >= 0) room.setReady(n);
    });
  });

  $effect(() => {
    if (room.round < 0) return;
    ball = null;
    missed = false;
    nth = 0;
    mine = null;
  });
  $effect(() => {
    const round = room.round;
    if (round < 0 || room.count > 0 || me < 0) return;
    const send = (b: Ball) => {
      mine = { k: "b", n: round, c: ++nth, b: flip(b) };
      room.send(mine);
    };
    if (round % 2 === me) {
      const first = serve(rng(start.seed, round), 1);
      ball = first;
      send(first);
    }
    // It may have got lost.
    const again = setInterval(() => mine && room.send(mine), 700);
    let last = performance.now();
    let frame = requestAnimationFrame(function draw(now) {
      const secs = Math.min(0.1, Math.max(0, (now - last) / 1000));
      last = now;
      if (held) bat = Math.min(WIDE - BAT, Math.max(0, bat + held * 120 * secs));
      if (ball && !missed) {
        let b = fly(ball, secs);
        if (b.vy > 0 && b.y > LONG) b = { ...b, y: LONG }; // They haven't said yet.
        if (b.vy < 0 && b.y <= 0) {
          if (hits(b.x, bat)) {
            b = bounce(b, bat);
            hit++;
            send(b);
          } else {
            missed = true;
            if (me === 0) room.won(1, play);
            else room.setOut(round);
          }
        }
        ball = b;
      }
      tell(now);
      frame = requestAnimationFrame(draw);
    });
    return () => {
      cancelAnimationFrame(frame);
      clearInterval(again);
    };
  });
  $effect(() => {
    if (me === 0 && room.round >= 0 && room.out[1] === room.round) untrack(() => room.won(0, play));
  });

  let told = 0;
  let toldX = -1;
  function tell(now: number) {
    if (now - told < 60 || bat === toldX) return;
    told = now;
    toldX = bat;
    room.send({ k: "p", x: Math.round(bat * 10) / 10 });
  }

  let held = 0;
  $effect(() => onKeys((e, down) => {
    const way = e.code === "ArrowLeft" || e.code === "KeyA" ? -1 : e.code === "ArrowRight" || e.code === "KeyD" ? 1 : 0;
    if (!way || (down && room.round < 0)) return false;
    if (down) held = way;
    else if (held === way) held = 0;
    return true;
  }));
  let field: HTMLDivElement | undefined = $state();
  function follow(e: PointerEvent) {
    if (!field || me < 0) return;
    const r = field.getBoundingClientRect();
    bat = Math.min(WIDE - BAT, Math.max(0, ((e.clientX - r.left) / r.width) * WIDE - BAT / 2));
  }
  const other = $derived(me === 1 ? 0 : 1);
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="field" bind:this={field} onpointermove={follow} onpointerdown={follow}>
  <svg viewBox="-2 -5 {WIDE + 4} {LONG + 10}" role="img" aria-label="Table">
    <line x1="0" x2={WIDE} y1={LONG / 2} y2={LONG / 2} />
    <text x={WIDE / 2} y={LONG / 2 - 16}>{s.wins[other]}</text>
    <text x={WIDE / 2} y={LONG / 2 + 30}>{s.wins[Math.max(me, 0)]}</text>
    <rect class="theirs" x="0" y="-4" width={BAT} height="3.4" rx="1.7" fill="var(--p{other})" style:transform="translateX({theirs}px)" />
    <rect x={bat} y={LONG + 0.6} width={BAT} height="3.4" rx="1.7" fill="var(--p{Math.max(me, 0)})" />
    {#if ball}{#key hit}<circle cx={ball.x} cy={LONG - ball.y} r="2.4" />{/key}{/if}
  </svg>
  {#if me < 0}<p>Only the two of them see the ball. The score is here.</p>{/if}
  <Lobby {room} {s} {me} {names} {over} how="Move your bat with the mouse, a finger or the arrow keys." />
</div>

<style>
  .field { position: relative; height: min(100cqh - 24px, (100cqw - 24px) * 150 / 104, 700px); aspect-ratio: 104 / 150; background: linear-gradient(#173a4c, #14303f); border-radius: 16px; overflow: hidden; touch-action: none; cursor: none; }
  .field:has(:global(button)) { cursor: default; }
  svg { display: block; width: 100%; height: 100%; }
  line { stroke: rgba(255, 255, 255, 0.35); stroke-width: 0.7; stroke-dasharray: 3 2.4; }
  text { fill: rgba(255, 255, 255, 0.13); font-size: 30px; font-weight: 700; text-anchor: middle; }
  circle { fill: #fff; animation: hit 180ms ease-out; }
  @keyframes hit { from { r: 3.6; } }
  .theirs { transition: transform 70ms linear; }
  p { position: absolute; inset: auto 0 45%; text-align: center; color: var(--muted); }
</style>
