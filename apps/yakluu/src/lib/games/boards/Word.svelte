<script lang="ts">
  import type { BoardProps } from "../board";
  import { at, done, found, marks, points, TRIES, type Word } from "../rules/word";
  import { known, SIZE } from "../words/answers";
  import { pressed, stay } from "../words/keys";

  let { s, me, names, turn, over, play, keep }: BoardProps<Word, string> = $props();

  const ROWS = $derived(s.lang === "es" ? ["qwertyuiop", "asdfghjklñ", "zxcvbnm"] : ["qwertyuiop", "asdfghjkl", "zxcvbnm"]);
  const SAY = ["not in the word", "somewhere else", "right place"];
  const count = $derived(s.words.length);
  /** The word I'm at. */
  const now = $derived(me < 0 ? count : at(s, me));
  // svelte-ignore state_referenced_locally
  let seen = $state(keep.get<number>("seen") ?? 0);
  /** Still looking for one, and I've seen how the one before went. */
  const playing = $derived(!over && now < count && now <= seen);
  /** The one to look back at. */
  let picked = $state(-1);
  const back = $derived(picked >= 0 ? picked : me < 0 && !over ? Math.min(...s.tries.map((_, i) => at(s, i)), count - 1) : Math.max(0, Math.min(now, count) - 1));
  const open = $derived(!!over || (me >= 0 && done(s, me, back)));
  const seats = $derived(names.map((_, i) => i).sort((a, b) => Number(b === me) - Number(a === me)));

  let draft = $state("");
  /** On its way. */
  let sent = $state("");
  let note = $state("");
  let shakes = $state(0);
  const mine = $derived(playing ? s.tries[me][now] : []);
  const best = $derived.by(() => {
    const b: Record<string, number> = {};
    for (const t of mine) marks(t, s.words[now]).forEach((m, i) => (b[t[i]] = Math.max(b[t[i]] ?? 0, m)));
    return b;
  });

  function type(c: string) {
    if (!playing || !s.words[now]) return;
    note = "";
    if (draft.length < SIZE) draft += c;
  }
  function erase() {
    note = "";
    draft = draft.slice(0, -1);
  }
  async function enter() {
    if (!playing || !turn || sent) return;
    if (draft.length < SIZE) return no("Five letters, please");
    if (!known(s.lang, draft)) return no(`${draft.toUpperCase()} isn't in the word list`);
    sent = draft;
    draft = "";
    if (!(await play(sent)) && !draft) draft = sent;
    sent = "";
  }
  function no(why: string) {
    note = why;
    shakes++;
  }
  function next() {
    seen = now;
    keep.set("seen", seen);
  }
  function keydown(e: KeyboardEvent) {
    const key = pressed(e);
    if (key === null || me < 0 || over) return;
    if (key === "Enter") {
      if (playing) enter();
      else if (now < count) next();
    } else if (key === "Backspace") erase();
    else if (key.length === 1 && ROWS.some((r) => r.includes(key.toLowerCase()))) type(key.toLowerCase());
    else return;
    e.preventDefault();
  }
</script>

<svelte:window onkeydown={keydown} />

{#snippet squares(seat: number, w: number, letters: boolean)}
  {@const tries = s.tries[seat][w]}
  <div class="squares" class:letters role="img"
    aria-label={letters ? tries.map((t) => t.toUpperCase()).join(", ") || "No tries yet" : `${tries.length} of ${TRIES} tries${found(s, seat, w) ? ", found it" : ""}`}>
    {#each { length: TRIES } as _, r (r)}
      {@const m = tries[r] ? marks(tries[r], s.words[w]) : []}
      {#each { length: SIZE } as _, c (c)}<i class="m{m[c] ?? ''}">{letters ? (tries[r]?.[c] ?? "") : ""}</i>{/each}
    {/each}
  </div>
{/snippet}

{#if !s.words.every(Boolean)}
  <p class="old">This game has newer words than your YaKluu. Update it to play.</p>
{:else if playing}
  <div class="play">
    <div class="others">
      {#each seats.filter((i) => i !== me) as i (i)}
        <div class="other"><span style:--c="var(--p{i})">{names[i]}</span>{@render squares(i, now, false)}</div>
      {/each}
    </div>
    <div class="mine">
      {#key shakes}
        <div class="tries" class:shake={shakes > 0 && note}>
          {#each { length: TRIES } as _, r (r)}
            {@const word = mine[r] ?? (r === mine.length ? sent || draft : r === mine.length + 1 && sent ? draft : "")}
            {@const m = mine[r] ? marks(word, s.words[now]) : null}
            {#each { length: SIZE } as _, c (c)}
              <span class="tile {m ? `m${m[c]}` : ''}" class:typed={!m && word[c]} class:new={r === mine.length - 1} style:--i={c}
                role="img" aria-label={word[c] ? `${word[c].toUpperCase()}${m ? `, ${SAY[m[c]]}` : ""}` : "empty"}>{word[c] ?? ""}</span>
            {/each}
          {/each}
        </div>
      {/key}
      <p class="note" class:bad={note} role="status">
        {#if note}{note}{:else if !mine.length && now === 0}<i class="key m2"></i> right place <i class="key m1"></i> somewhere else{:else}Word {now + 1} of {count}{/if}
      </p>
    </div>
    <div class="keys" role="group" aria-label="Keyboard">
      {#each ROWS as row, i (row)}
        <div class="row">
          {#if i === 2}<button class="key wide" onmousedown={stay} onclick={enter}>Enter</button>{/if}
          {#each row as c (c)}
            <button class="key {c in best ? `m${best[c]}` : ''}" aria-label="{c.toUpperCase()}{c in best ? `, ${SAY[best[c]]}` : ''}" onmousedown={stay} onclick={() => type(c)}>{c}</button>
          {/each}
          {#if i === 2}
            <button class="key wide" aria-label="Delete a letter" onmousedown={stay} onclick={erase}>
              <svg viewBox="0 0 24 24" width="22" height="22" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M8 5h13v14H8l-6-7zM12 9.5l5 5m0-5-5 5" /></svg>
            </button>
          {/if}
        </div>
      {/each}
    </div>
  </div>
{:else}
  <div class="done">
    {#if count > 1 && (over || me < 0 || now === count)}
      <div class="tabs">
        {#each s.words as _, w (w)}<button class="btn" class:on={w === back} aria-pressed={w === back} onclick={() => (picked = w)}>Word {w + 1}</button>{/each}
      </div>
    {/if}
    {#if open}
      <div class="was">
        {#if me >= 0 && found(s, me, back)}<p>You got it in {s.tries[me][back].length}</p>{:else}<p>The word was</p>{/if}
        <div class="answer" role="img" aria-label={s.words[back].toUpperCase()}>{#each s.words[back] as c, i (i)}<span class="tile m2 new" style:--i={i}>{c}</span>{/each}</div>
      </div>
    {/if}
    <div class="all">
      {#each seats as i (i)}
        <div class="one">
          <b style:--c="var(--p{i})">{names[i]}</b>
          {@render squares(i, back, open)}
          <span class="got">{#if done(s, i, back)}{#if open}{points(s, i, back) ? `+${points(s, i, back)}` : "Not found"}{:else}Done{/if}{:else if over}Didn't finish{:else}Still looking{/if}</span>
        </div>
      {/each}
    </div>
    {#if now < count && !over && me >= 0}<button class="btn go" onclick={next}>Next word</button>{/if}
  </div>
{/if}

<style>
  .old { color: var(--muted); text-align: center; max-width: 340px; }
  .play { width: 100%; height: 100%; display: grid; grid-template: "others" auto "mine" 1fr "keys" auto / minmax(0, 1fr); gap: 6px; justify-items: center;
    --t: min((100cqw - 60px) / 5, (100cqh - 268px) / 6, 64px); }
  .others { grid-area: others; display: flex; gap: 12px; max-width: 100%; overflow-x: auto; }
  .other { display: grid; justify-items: center; gap: 3px; font-size: 11px; color: var(--muted); }
  .other span, .one b { max-width: 90px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; border-bottom: 2px solid var(--c); }
  .other span { max-width: 60px; }
  .mine { grid-area: mine; align-self: center; display: grid; justify-items: center; gap: 4px; }
  .tries { display: grid; grid-template-columns: repeat(5, var(--t)); gap: 5px; }
  .tile { display: grid; place-items: center; width: var(--t); height: var(--t); border: 2px solid var(--line); border-radius: 8px; font-size: calc(var(--t) * 0.52); font-weight: 750; text-transform: uppercase; line-height: 1; }
  .tile.typed { border-color: var(--muted); animation: pop 90ms ease-out; }
  /* Told apart by shape too: in place is square, somewhere else is round. */
  .m2 { background: var(--ok); border-color: var(--ok); color: #06281a; }
  .m1 { background: var(--warn); border-color: var(--warn); color: #332100; }
  .m0 { background: var(--panel2); border-color: var(--panel2); color: var(--muted); }
  .tile.m1 { border-radius: 50%; }
  .tile.new:is(.m0, .m1, .m2) { animation: flip 320ms calc(var(--i) * 90ms) backwards; }
  .shake { animation: shake 380ms; }
  .note { margin: 0; min-height: 22px; font-size: 13px; color: var(--muted); display: flex; align-items: center; gap: 6px; }
  .note.bad { color: var(--warn); font-weight: 600; }
  .note .key { width: 14px; height: 14px; border-radius: 3px; }
  .note .key.m1 { border-radius: 50%; margin-left: 8px; }
  .keys { grid-area: keys; width: min(100%, 560px); display: grid; gap: 6px; touch-action: manipulation; user-select: none; -webkit-user-select: none; }
  .row { display: flex; gap: 5px; justify-content: center; }
  button.key { flex: 0 1 50px; height: 44px; min-width: 0; padding: 0; border: 0; border-radius: 8px; background: #3a4152; font-weight: 650; font-size: 16px; text-transform: uppercase; display: grid; place-items: center; }
  button.key.m2 { background: var(--ok); }
  button.key.m1 { background: var(--warn); border-radius: 22px; }
  button.key.m0 { background: var(--panel); color: var(--dim); }
  button.key.wide { flex: 0 1 78px; font-size: 13px; text-transform: none; }
  button.key:active { transform: scale(0.94); }

  .squares { display: grid; grid-template-columns: repeat(5, 6px); gap: 1.5px; }
  .squares i { height: 6px; border-radius: 1px; background: var(--panel2); font-style: normal; }
  .squares i.m2 { background: var(--ok); }
  .squares i.m1 { background: var(--warn); border-radius: 50%; }
  .squares i.m0 { background: #4a5163; transform: scale(0.6); }
  .squares.letters { grid-template-columns: repeat(5, 25px); gap: 3px; }
  .squares.letters i { height: 25px; border-radius: 5px; display: grid; place-items: center; font-size: 14px; font-weight: 700; text-transform: uppercase; background: var(--panel); }
  .squares.letters i.m2 { background: var(--ok); }
  .squares.letters i.m1 { background: var(--warn); border-radius: 50%; }
  .squares.letters i.m0 { background: var(--panel2); transform: none; }

  .done { width: 100%; max-height: 100%; overflow-y: auto; display: grid; justify-items: center; gap: 16px; padding: 4px 0; }
  .tabs { display: flex; flex-wrap: wrap; gap: 6px; justify-content: center; }
  .tabs .on { border-color: var(--accent); color: var(--accent); }
  .was { display: grid; justify-items: center; gap: 6px; --t: 46px; }
  .was p { margin: 0; color: var(--muted); }
  .answer { display: flex; gap: 5px; }
  .all { display: flex; flex-wrap: wrap; gap: 14px 22px; justify-content: center; }
  .one { display: grid; justify-items: center; gap: 6px; font-size: 13px; }
  .one .squares:not(.letters) { grid-template-columns: repeat(5, 14px); gap: 3px; }
  .one .squares:not(.letters) i { height: 14px; }
  .got { color: var(--muted); font-variant-numeric: tabular-nums; }

  @container (min-width: 700px) {
    .play { grid-template: "others mine ." 1fr "keys keys keys" auto / 1fr auto 1fr; --t: min((100cqh - 200px) / 6, 64px); }
    .others { justify-self: end; align-self: center; flex-wrap: wrap; justify-content: center; max-width: 240px; margin-right: 24px; }
    .other .squares { grid-template-columns: repeat(5, 9px); }
    .other .squares i { height: 9px; }
    .other span { max-width: 70px; font-size: 12px; }
  }
  @media (prefers-reduced-motion: reduce) { .tile.new:is(.m0, .m1, .m2) { animation: none; } }
  @keyframes pop { from { transform: scale(0.85); } }
  @keyframes flip { from { transform: rotateX(90deg); } }
  @keyframes shake { 20%, 60% { transform: translateX(-7px); } 40%, 80% { transform: translateX(7px); } }
</style>
