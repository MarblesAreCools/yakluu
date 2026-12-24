<script lang="ts">
  import type { BoardProps } from "../board";
  import { allowed, color, kind, SKIP, TURN, TWO, WILD, WILD4, type Happened, type Last, type LastMove } from "../rules/last";

  let { s, me, names, turn, over, play }: BoardProps<Last, LastMove> = $props();
  /** A wild card that waits for its color, or -1. */
  let wild = $state(-1);
  let said = $state(false);

  // Each color has a shape too, for those who can't tell them apart.
  const COLORS = ["red", "yellow", "green", "blue"];
  const SHAPES = ["M12 2a10 10 0 1 0 0 20a10 10 0 1 0 0-20z", "M12 2.5L23 21.5H1z", "M3 3h18v18H3z", "M12 0.5L23.5 12L12 23.5L0.5 12z"];
  const KINDS: Record<number, string> = { [SKIP]: "skip", [TURN]: "turn around", [TWO]: "draw 2", [WILD]: "wild card", [WILD4]: "wild draw 4" };

  const hand = $derived(me < 0 ? [] : [...s.hands[me]].sort((a, b) => color(a) - color(b) || kind(a) - kind(b) || a - b));
  /** In the order they sit, from my left. */
  const others = $derived(s.hands.map((_, i) => (Math.max(me, -1) + 1 + i) % s.hands.length).filter((p) => p !== me));
  const many = $derived(s.hands.length > 2);
  const top = $derived(s.pile.at(-1)!);
  const under = $derived(s.pile.at(-2));
  const fits = $derived(turn && hand.some((c) => allowed(s, c)));
  const warn = $derived(fits && hand.length === 2);

  const named = (card: number) => (color(card) === 4 ? KINDS[kind(card)] : `${COLORS[color(card)]} ${KINDS[kind(card)] ?? kind(card)}`);
  const tilt = (card: number) => `${(card * 37) % 13 - 6}deg`;

  function tell(h: Happened): string {
    const who = names[h.seat];
    const whom = h.to === me ? "you" : names[h.to];
    if (h.what === "draw") return `${who} drew a card`;
    if (h.what === "pass") return `${who} kept it`;
    const k = kind(h.card);
    let text = `${who} played ${k === WILD ? `a wild card: ${COLORS[h.color]}` : named(h.card)}`;
    if (k === TWO) text = `${who} made ${whom} draw 2`;
    else if (k === WILD4) text = `${who} made ${whom} draw 4. Color: ${COLORS[h.color]}`;
    else if (h.to !== -1) text = `${who} skipped ${whom}`;
    else if (k === TURN) text = `${who} turned the game around`;
    return h.forgot ? `${text}, but forgot “Last card!” and drew 2` : text;
  }

  async function put(card: number, picked?: number) {
    if (color(card) === 4 && picked === undefined) return void (wild = card);
    await play({ play: card, ...(picked === undefined ? {} : { color: picked }), last: said && warn });
  }
  // Every move starts afresh.
  $effect(() => {
    if (turn) return;
    wild = -1;
    said = false;
  });
</script>

{#snippet shape(c: number)}<svg class="shape" viewBox="0 0 24 24" aria-hidden="true"><path d={SHAPES[c]} /></svg>{/snippet}

{#snippet face(card: number)}
  {@const k = kind(card)}
  {#if color(card) === 4}
    <span class="face wild">
      <span class="four">{#each COLORS as c, i (c)}<span class={c}>{@render shape(i)}</span>{/each}</span>
      {#if k === WILD4}<b>+4</b>{/if}
    </span>
  {:else}
    <span class="face {COLORS[color(card)]}">
      {@render shape(color(card))}
      {#if k === SKIP}<svg class="sign" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="8.5" /><path d="M6 18L18 6" /></svg>
      {:else if k === TURN}<svg class="sign" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 9h13M13 4.5L17.5 9L13 13M20 16H7M11 11.5L6.5 16L11 20" /></svg>
      {:else}<b>{k === TWO ? "+2" : k}</b>{/if}
    </span>
  {/if}
{/snippet}

<div class="table">
  <div class="others">
    {#each others as p, i (p)}
      {#if many && (i || me >= 0)}<span class="way" aria-hidden="true">{s.dir === 1 ? "›" : "‹"}</span>{/if}
      <div class="other" class:on={s.next === p && !over} class:one={s.hands[p].length === 1} role="img" aria-label="{names[p]}: {s.hands[p].length} {s.hands[p].length === 1 ? 'card' : 'cards'}">
        <span class="back">{s.hands[p].length}</span>
        <span class="name" style:--c="var(--p{p})">{names[p]}</span>
      </div>
    {/each}
  </div>
  {#if many}<div class="dir">{s.dir === 1 ? "Going right →" : "← Going left"}</div>{/if}

  <div class="mid">
    <button class="deck" class:glow={turn && !fits} disabled={!turn || s.drew !== -1} aria-label="Draw a card" onclick={() => play({ draw: true })}><span>Draw</span></button>
    <div class="pile {COLORS[s.color]}" role="img" aria-label="On the pile: {named(top)}. The color is {COLORS[s.color]}.">
      {#if under !== undefined}<span class="card" style:--tilt={tilt(under)}>{@render face(under)}</span>{/if}
      {#key s.pile.length + top}<span class="card in" style:--tilt={tilt(top)}>{@render face(top)}</span>{/key}
    </div>
    <div class="info">
      <span class="now {COLORS[s.color]}">{@render shape(s.color)}{COLORS[s.color]}</span>
      <ol role="log" aria-live="polite">
        {#each s.log.slice(-3) as h, i (s.log.length - i)}<li>{tell(h)}</li>{:else}<li>Match the color or the number</li>{/each}
      </ol>
    </div>
  </div>

  <div class="do">
    {#if wild !== -1 && turn}
      {#each COLORS as c, i (c)}<button class="pick {c}" onclick={() => put(wild, i)}>{@render shape(i)}{c}</button>{/each}
      <button class="btn ghost" aria-label="Another card" onclick={() => (wild = -1)}>✕</button>
    {:else}
      {#if turn && s.drew !== -1}<span>You drew this one: play it, or</span><button class="btn" onclick={() => play({ pass: true })}>Keep it</button>
      {:else if turn && !fits}<span>Nothing fits. Draw a card.</span>{/if}
      {#if warn}<button class="btn say" class:said aria-pressed={said} onclick={() => (said = !said)}>{said ? "✓ Last card!" : "Say “Last card!”"}</button>{/if}
    {/if}
  </div>

  {#if me >= 0}
    <div class="hand" role="group" aria-label="Your cards" style:--per={hand.length <= 5 ? 5 : hand.length <= 14 ? 7 : 8} style:--most="{hand.length <= 10 ? 72 : hand.length <= 20 ? 58 : 50}px">
      {#each hand as c (c)}
        <button class="card" class:can={turn && allowed(s, c)} class:not={turn && !allowed(s, c)} class:chosen={wild === c} disabled={!turn || !allowed(s, c)} aria-label={named(c)} onclick={() => put(c)}>{@render face(c)}</button>
      {/each}
    </div>
  {:else}<p class="watch">You're watching this one.</p>{/if}
</div>

<style>
  .table { width: 100cqw; height: 100cqh; display: flex; flex-direction: column; align-items: center; gap: 6px; }
  .red { --k: #f47a70; } .yellow { --k: #f5c451; } .green { --k: #4fd196; } .blue { --k: #7c9aff; }

  .others { display: flex; flex-wrap: wrap; justify-content: center; align-items: center; gap: 4px 6px; }
  .other { display: flex; align-items: center; gap: 6px; background: var(--panel); border: 1.5px solid transparent; border-radius: 10px; padding: 3px 8px 3px 4px; font-size: 12px; }
  .other.on { border-color: var(--ok); }
  .back { display: grid; place-items: center; width: 24px; height: 32px; border-radius: 5px; border: 1.5px solid #59627a; font-weight: 700; font-size: 13px;
    background: repeating-linear-gradient(45deg, #323a4f 0 4px, #2a3143 4px 8px); }
  .one .back { background: var(--warn); border-color: #fff; color: #1a1d26; animation: beat 0.9s ease infinite alternate; }
  .name { max-width: 64px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; border-bottom: 2px solid var(--c); }
  .way { color: var(--muted); font-size: 18px; line-height: 1; }
  .dir { font-size: 12px; color: var(--muted); }

  .mid { flex: 1; min-height: 96px; display: flex; align-items: center; justify-content: center; gap: 16px; max-width: 100%; --w: min(76px, 19cqw, 17cqh); }
  .deck { width: var(--w); aspect-ratio: 5 / 7; flex: none; border-radius: 10px; border: 2px solid #59627a; background: repeating-linear-gradient(45deg, #323a4f 0 7px, #2a3143 7px 14px);
    box-shadow: 3px 3px 0 #222838, 5px 5px 0 #323a4f; display: grid; place-items: center; font-size: 12px; font-weight: 700; touch-action: manipulation; }
  .deck span { background: rgba(18, 20, 25, 0.75); border-radius: 6px; padding: 2px 7px; }
  .deck:disabled { cursor: default; opacity: 0.75; }
  .deck.glow { border-color: var(--ok); animation: glow 0.9s ease infinite alternate; }
  .pile { position: relative; width: var(--w); aspect-ratio: 5 / 7; flex: none; margin: 0 6px; border-radius: 12px; box-shadow: 0 0 0 5px var(--bg), 0 0 0 8px var(--k), 0 0 26px color-mix(in srgb, var(--k) 45%, transparent); }
  .pile .card { position: absolute; inset: 0; width: 100%; rotate: var(--tilt); }
  .pile .in { animation: land 260ms cubic-bezier(0.2, 0.9, 0.3, 1.2); }
  .info { min-width: 0; width: 230px; }
  .now { display: inline-flex; align-items: center; gap: 6px; background: var(--k); color: #1a1d26; font-weight: 700; border-radius: 999px; padding: 2px 11px 2px 8px; font-size: 13px; text-transform: capitalize; }
  .now .shape { width: 12px; fill: #1a1d26; }
  ol { list-style: none; margin: 6px 0 0; padding: 0; font-size: 13px; line-height: 1.35; color: var(--muted); }
  li { overflow-wrap: anywhere; }
  li:last-child { color: var(--text); font-weight: 600; }

  .do { min-height: 40px; display: flex;  align-items: center; justify-content: center; gap: 7px; font-size: 13px; }
  .say { border-color: var(--warn); color: var(--warn); font-weight: 700; animation: glow 0.9s ease infinite alternate; }
  .say.said { background: var(--warn); color: #1a1d26; animation: none; }
  .pick { display: flex; align-items: center; gap: 6px; height: 40px; border: 0; border-radius: 10px; padding: 0 10px; background: var(--k); color: #1a1d26; font-weight: 700; text-transform: capitalize; }
  .pick .shape { width: 14px; fill: #1a1d26; }

  .hand { display: flex; flex-wrap: wrap; justify-content: center; gap: 6px; width: 100%; max-height: 47cqh; overflow-y: auto; padding: 12px 3px 3px; --w: min(var(--most), (100cqw - 6px - (var(--per) - 1) * 6px) / var(--per)); }
  .card { display: block; width: var(--w); aspect-ratio: 5 / 7; flex: none; padding: 0; border: 0; background: none; border-radius: 13%; touch-action: manipulation; }
  .hand .card { animation: land 260ms ease; transition: translate 120ms ease, filter 120ms ease; }
  .card:disabled { cursor: default; }
  .can { translate: 0 -5px; }
  .can .face { box-shadow: 0 0 0 2px #fff, 0 5px 14px rgba(0, 0, 0, 0.5); }
  .can:hover { translate: 0 -8px; }
  .not { filter: brightness(0.5) saturate(0.7); }
  .chosen .face { box-shadow: 0 0 0 3px var(--ok); }
  .face { position: relative; display: grid; place-items: center; width: 100%; height: 100%; border-radius: 10px; background: var(--k); color: #1a1d26; box-shadow: inset 0 0 0 1px rgba(0, 0, 0, 0.25); container-type: size; }
  .face > * { grid-area: 1 / 1; }
  .face > .shape { width: 84cqw; fill: rgba(255, 255, 255, 0.42); }
  .face b { font-size: 50cqw; line-height: 1; letter-spacing: -0.04em; position: relative; }
  .sign { width: 54cqw; fill: none; stroke: #1a1d26; stroke-width: 3; stroke-linecap: round; stroke-linejoin: round; position: relative; }
  .wild { background: #262c3b; box-shadow: inset 0 0 0 1.5px #69738d; }
  .four { display: grid; grid-template-columns: 1fr 1fr; gap: 8cqw; width: 72cqw; }
  .four .shape { display: block; fill: var(--k); }
  .wild b { background: #fff; border-radius: 6px; padding: 1px 4px; font-size: 38cqw; }
  .watch { color: var(--muted); }
  @keyframes land { from { transform: translateY(-26px) scale(1.15); opacity: 0; } }
  @keyframes glow { to { box-shadow: 0 0 0 3px color-mix(in srgb, var(--ok) 45%, transparent); } }
  @keyframes beat { to { scale: 1.12; } }
  @container (max-width: 560px) {
    .mid { gap: 12px; }
    .info { width: auto; flex: 1; }
  }
</style>
