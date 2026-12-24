<script lang="ts">
  import { tick } from "svelte";
  import type { BoardProps } from "../board";
  import { ahead, type Best, type BestMove } from "../rules/best";
  import Race from "./Race.svelte";

  let { s, me, names, over, play, keep }: BoardProps<Best, BestMove> = $props();
  const TRIES = 5;
  const EARLY = 600;
  /** So that a second, nervous tap doesn't start the next try. */
  const PAUSE = 400;

  // Kept, so that opening the game again isn't a way to start over.
  // svelte-ignore state_referenced_locally
  let tries = $state<number[]>(keep.get("tries") ?? []);
  let now = $state<"ready" | "wait" | "go">("ready");
  let early = $state(false);
  let since = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => () => clearTimeout(timer));

  const result = $derived.by((): BestMove | null => {
    if (tries.length < TRIES) return null;
    const ms = Math.round(tries.reduce((a, b) => a + b, 0) / TRIES);
    return { score: -ms, note: `${ms} ms` };
  });

  function start() {
    now = "wait";
    timer = setTimeout(green, 1200 + Math.random() * 2800);
  }
  async function green() {
    now = "go";
    since = performance.now();
    // From when it's really on screen.
    await tick();
    requestAnimationFrame(() => now === "go" && (since = performance.now()));
  }
  function done(ms: number, tooEarly: boolean) {
    clearTimeout(timer);
    early = tooEarly;
    tries = [...tries, ms];
    keep.set("tries", tries);
    now = "ready";
    since = performance.now();
  }
  function tap() {
    if (now === "wait") done(EARLY, true);
    else if (now === "go") done(Math.max(1, Math.round(performance.now() - since)), false);
    else if (!tries.length || performance.now() - since > PAUSE) start();
  }
  /** Not looking: that try doesn't count. */
  function away() {
    if (!document.hidden || now === "ready") return;
    clearTimeout(timer);
    now = "ready";
  }
  function key(e: KeyboardEvent) {
    if ((e.key !== " " && e.key !== "Enter") || e.repeat || result || me < 0 || s.done[me]) return;
    const on = e.target as HTMLElement;
    if (on.closest?.("input, textarea, [contenteditable]") || (on.closest?.("button") && !on.closest(".pad"))) return;
    e.preventDefault();
    tap();
  }
</script>

<svelte:window onkeydown={key} />
<svelte:document onvisibilitychange={away} />

{#if me < 0 || s.done[me] || result}
  <Race {s} {me} {names} {over} {play} {result} />
{:else}
  <div class="all">
    <button class="pad {now}" class:early={now === "ready" && early} onpointerdown={tap}>
      {#if now === "wait"}<b>Wait for green…</b>
      {:else if now === "go"}<b>Tap!</b>
      {:else if tries.length}<b>{early ? "Too early" : `${tries.at(-1)} ms`}</b><span>{early ? `That one counts as ${EARLY} ms. ` : ""}Tap for the next one</span>
      {:else}<b>Tap to start</b><span>Then wait for green, and tap as fast as you can. Five times; your average counts.</span>{/if}
    </button>
    <ol aria-label="Your tries">
      {#each { length: TRIES } as _, i (i)}<li class:on={i === tries.length}>{tries[i] ?? "–"}</li>{/each}
    </ol>
    <p>{ahead(s, names)}</p>
  </div>
{/if}

<style>
  .all { display: flex; flex-direction: column; align-items: center; gap: 12px; width: min(560px, 100cqw); }
  .pad { width: 100%; height: min(300px, 100cqh - 90px); border: 0; border-radius: 26px; background: var(--panel2); display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; padding: 20px;
    touch-action: none; user-select: none; -webkit-user-select: none; -webkit-tap-highlight-color: transparent; }
  .pad b { font-size: 32px; line-height: 1.2; }
  .pad span { max-width: 320px; color: var(--muted); }
  .wait { background: #a8403f; }
  .go { background: #2fc27f; color: #06281a; }
  .early { box-shadow: inset 0 0 0 3px var(--bad); }
  ol { list-style: none; display: flex; gap: 8px; margin: 0; padding: 0; }
  li { min-width: 52px; text-align: center; background: var(--panel); border: 1.5px solid transparent; border-radius: 9px; padding: 5px 6px; font-variant-numeric: tabular-nums; }
  .on { border-color: var(--accent); }
  p { margin: 0; min-height: 1.45em; color: var(--muted); text-align: center; }
</style>
