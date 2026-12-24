<script lang="ts">
  import type { BoardProps } from "../board";
  import { clean, fold, isWord, LETTERS, LONGEST, LONGEST_HINT, MISSES, setter, type Hangman, type HangmanMove } from "../rules/hangman";

  let { s, me, names, turn, over, play }: BoardProps<Hangman, HangmanMove> = $props();
  let word = $state("");
  let hint = $state("");
  let whole = $state("");
  /** Writing the whole thing instead of a letter. */
  let all = $state(false);

  const by = $derived(setter(s));
  const last = $derived(s.ends.at(-1));
  const mine = $derived(me === by);
  const left = $derived(MISSES - s.misses);
  // The word itself stays out of the page, unless it's mine: only letters found are in it.
  const words = $derived(s.word.split(" ").map((w) => [...w].map((c) => {
    const found = !LETTERS.includes(fold(c)) || s.tried.includes(fold(c));
    return { c: found || mine ? c : "", found };
  })));
  const longest = $derived(Math.min(14, Math.max(...words.map((w) => w.length))));
  const spoken = $derived(words.map((w) => w.map((x) => x.c || "blank").join(" ")).join(", then "));
  const inWord = $derived(new Set(words.flat().filter((x) => x.found).map((x) => fold(x.c))));

  async function set(e: SubmitEvent) {
    e.preventDefault();
    if (!turn || !isWord(clean(word))) return;
    if (await play({ set: clean(word), hint: clean(hint) })) word = hint = "";
  }
  async function guess(e: SubmitEvent) {
    e.preventDefault();
    if (turn && isWord(clean(whole)) && (await play({ word: clean(whole) }))) {
      whole = "";
      all = false;
    }
  }
  function key(e: KeyboardEvent) {
    if (!turn || !s.word || all || e.ctrlKey || e.metaKey || e.altKey || (e.target as HTMLElement).closest?.("input, textarea, [contenteditable]")) return;
    const letter = fold(e.key);
    if (letter.length === 1 && LETTERS.includes(letter) && !s.tried.includes(letter)) play({ letter });
  }

  // Where the balloons float, and their colors.
  const BALLOONS = [[60, 34, 0], [100, 22, 1], [140, 34, 2], [38, 66, 3], [80, 62, 4], [121, 62, 5], [162, 66, 6]];
</script>

<svelte:window onkeydown={key} />

<div class="table">
  {#if s.word}
    <svg class="sky" viewBox="0 0 200 190" role="img" aria-label="{left} of {MISSES} balloons left">
      <path d="M0 184Q50 176 100 183T200 182V190H0z" fill="#2c4a3e" />
      {#each BALLOONS as [x, y, c], i (i)}
        {#if i < left}
          <g class="balloon" style:--i={i}>
            <path d="M{x} {y + 21}Q{(x + 100) / 2 + 5} {y + 60} 100 132" stroke="#8a93a8" stroke-width="1.2" fill="none" />
            <path d="M{x - 4} {y + 25}L{x} {y + 19}L{x + 4} {y + 25}z" style:fill="var(--p{c})" />
            <ellipse cx={x} cy={y} rx="17" ry="20" style:fill="var(--p{c})" /><ellipse cx={x - 6} cy={y - 8} rx="3.5" ry="5.5" fill="#fff" opacity="0.45" />
          </g>
        {:else}
          <g class="pop" stroke-width="2.4" stroke-linecap="round" style:stroke="var(--p{c})">{#each [0, 60, 120, 180, 240, 300] as a (a)}<path d="M{x} {y - 6}V{y - 11}" transform="rotate({a} {x} {y})" />{/each}</g>
        {/if}
      {/each}
      <g class="gift" style:--low="{(MISSES - left) * 1.6}px">
        <rect x="80" y="138" width="40" height="32" rx="6" fill="#d99a55" /><rect x="77" y="131" width="46" height="10" rx="4" fill="#efb46e" />
        <circle cx="92" cy="153" r="2.6" fill="#3a2614" /><circle cx="108" cy="153" r="2.6" fill="#3a2614" />
        <path d={left > 4 ? "M93 159Q100 167 107 159" : left > 2 ? "M94 162H106" : "M93 165Q100 158 107 165"} stroke="#3a2614" stroke-width="2.2" fill="none" stroke-linecap="round" />
      </g>
    </svg>
    <div class="play">
      <div class="word" style:--n={longest} role="img" aria-label="The word: {spoken}">
        {#each words as w, i (i)}<span class="part">{#each w as x, j (j)}<span class="slot" class:sign={!LETTERS.includes(fold(x.c || "a"))} class:hid={!x.found}>{#if x.c}<b>{x.c}</b>{/if}</span>{/each}</span>{/each}
      </div>
      {#if s.hint}<p class="hint">Hint: {s.hint}</p>{/if}
      {#if s.wrong.length}<p class="wrong">Not {#each s.wrong as w, i (w)}{i ? ", " : ""}<s>{w}</s>{/each}</p>{/if}
      {#if turn && all}
        <form class="whole" onsubmit={guess}>
          <input bind:value={whole} maxlength={LONGEST} placeholder="The whole thing" aria-label="The whole word or phrase" autocomplete="off" autocapitalize="off" spellcheck="false" />
          <button class="btn go" disabled={!isWord(clean(whole))}>Guess</button>
          <button type="button" class="btn ghost" onclick={() => (all = false)}>Letters</button>
        </form>
        <p class="hint">Wrong costs one balloon.</p>
      {:else}
        <div class="keys" role="group" aria-label="Letters">
          {#each LETTERS as l (l)}
            {@const tried = s.tried.includes(l)}
            <button class:yes={tried && inWord.has(l)} class:no={tried && !inWord.has(l)} disabled={!turn || tried} aria-label="{l}{tried ? (inWord.has(l) ? ', right' : ', wrong') : ''}" onclick={() => play({ letter: l })}>{l}</button>
          {/each}
        </div>
        {#if turn}<button class="btn" onclick={() => (all = true)}>I know it!</button>
        {:else if mine}<p class="hint">Your word. {names[1 - by]} is guessing.</p>{/if}
      {/if}
    </div>
  {:else}
    <div class="between">
      {#if last}
        <div class="end">
          <span>{last.solved ? `${names[1 - last.setter]} got it:` : `${names[1 - last.setter]} didn't get it:`}</span>
          <strong>{last.word}</strong>
          <span class="got">{names[last.solved ? 1 - last.setter : last.setter]} +{last.points}</span>
        </div>
      {/if}
      {#if turn}
        <form class="set" onsubmit={set}>
          <h3>Set a word or phrase for {names[1 - me]}</h3>
          <input bind:value={word} maxlength={LONGEST} placeholder="Word or phrase" aria-label="Word or phrase" autocomplete="off" spellcheck="false" />
          <input bind:value={hint} maxlength={LONGEST_HINT} placeholder="A hint, if you like" aria-label="Hint" autocomplete="off" />
          <p class="hint">{word.trim() && !isWord(clean(word)) ? "Only letters, spaces, - and ', and at least 2 letters." : "English or Spanish letters. Accents don't matter, but Ñ does."}</p>
          <button class="btn go" disabled={!isWord(clean(word))}>Start</button>
        </form>
      {:else if !over}<p class="hint">{names[by]} {mine ? "are" : "is"} thinking of a word.</p>{/if}
    </div>
  {/if}
</div>

<style>
  .table { width: 100cqw; height: 100cqh; display: flex; align-items: center; justify-content: center; gap: 24px; }
  .sky { flex: none; width: min(300px, 34cqw); max-height: 92cqh; }
  .balloon { animation: float 2.6s ease-in-out calc(var(--i) * -0.7s) infinite alternate; }
  .pop { animation: pop 320ms ease-out; opacity: 0.35; }
  .gift { transform: translateY(var(--low)); transition: transform 400ms ease; }
  .play { display: flex; flex-direction: column; align-items: center; gap: 12px; min-width: 0; width: 470px; }
  .word { display: flex; flex-wrap: wrap; justify-content: center; gap: 10px 20px; --w: min(32px, (min(100cqw, 470px) - 8px) / var(--n) - 4px); }
  .part { display: flex; flex-wrap: wrap; justify-content: center; gap: 6px 4px; }
  .slot { display: grid; place-items: center; width: var(--w); height: calc(var(--w) * 1.3); border-bottom: 3px solid var(--muted); font-size: calc(var(--w) * 0.85); line-height: 1; }
  .slot b { animation: rise 260ms ease; }
  .slot.sign { border-color: transparent; width: calc(var(--w) * 0.6); }
  .hid b { opacity: 0.45; }
  p { margin: 0; text-align: center; font-size: 13px; }
  .hint { color: var(--muted); overflow-wrap: anywhere; }
  .wrong { color: var(--bad); }
  .keys { display: grid; grid-template-columns: repeat(9, 1fr); gap: 5px; width: 100%; }
  .keys button { height: 42px; padding: 0; border: 1px solid var(--line); border-radius: 8px; background: var(--panel2); font-weight: 650; font-size: 16px; text-transform: uppercase; touch-action: manipulation; }
  .keys button:not(:disabled):hover { background: var(--hover); }
  .keys button:disabled { cursor: default; opacity: 0.75; }
  .keys .yes:disabled { background: var(--ok); color: #06281a; opacity: 1; }
  .keys .no:disabled { background: none; opacity: 0.3; }
  .whole { display: flex; flex-wrap: wrap; justify-content: center; gap: 8px; width: 100%; }
  input { background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 10px 12px; font-size: 16px; min-width: 0; }
  .whole input { flex: 1 1 200px; }
  .between { display: flex; flex-direction: column; align-items: center; gap: 22px; width: min(380px, 100%); }
  .end { display: flex; flex-direction: column; align-items: center; gap: 2px; text-align: center; animation: rise 300ms ease; }
  .end strong { font-size: 26px; line-height: 1.2; overflow-wrap: anywhere; }
  .got { color: var(--ok); font-weight: 600; }
  .set { display: flex; flex-direction: column; gap: 9px; width: 100%; }
  h3 { margin: 0; font-size: 15px; text-align: center; }
  @keyframes float { to { transform: translateY(-5px); } }
  @keyframes pop { from { opacity: 1; scale: 1.5; transform-origin: center; transform-box: fill-box; } }
  @keyframes rise { from { transform: translateY(8px); opacity: 0; } }
  @container (max-width: 640px) {
    .table { flex-direction: column; justify-content: flex-start; gap: 10px; }
    /* A long phrase takes from the balloons; with auto margins, the top stays in reach even if that's not enough. */
    .sky { width: auto; flex: 0 1 min(180px, 32cqh); min-height: 84px; margin-top: auto; }
    .play { flex: none; width: 100%; gap: 9px; margin-bottom: auto; }
    .between { margin: auto; }
    .word { gap: 8px 16px; }
    .keys { grid-template-columns: repeat(7, 1fr); }
    .keys button { height: min(44px, 8cqh); }
  }
</style>
