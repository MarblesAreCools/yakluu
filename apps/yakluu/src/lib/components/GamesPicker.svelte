<script lang="ts">
  // Every game, and how to play the one that's picked.
  import { onMount } from "svelte";
  import { errText } from "../api";
  import { app } from "../app.svelte";
  import { games } from "../games/games.svelte";
  import { CATEGORIES, find, gameOf, GAMES, options, type Game } from "../games/list";
  import type { Options } from "../games/engine";
  import type { ContactView, GroupView } from "../types";
  import Avatar from "./Avatar.svelte";
  import GameIcon from "./GameIcon.svelte";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";

  let { contact, group, game, opt = {}, onclose }: { contact?: ContactView; group?: GroupView; game?: string; opt?: Options; onclose: () => void } = $props();
  const chat = $derived(group?.id ?? contact!.key);
  const others = $derived(group ? group.members.filter((p) => !p.me) : []);
  let q = $state("");
  // svelte-ignore state_referenced_locally
  let picked = $state<Game | null>(gameOf(game) ?? null);
  // svelte-ignore state_referenced_locally
  let how = $state<Options>(picked ? options(picked, opt) : {});
  /** In a group: who plays, besides me. */
  let who = $state<string[]>([]);
  // svelte-ignore state_referenced_locally
  if (picked) everyone(picked);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let asking = $state(false);
  const shown = $derived(q.trim() ? find(q) : null);
  const people = $derived(group ? who.length + 1 : 2);
  const fits = $derived(!!picked && people >= picked.min && people <= picked.max);

  function everyone(g: Game) {
    who = others.length < g.max ? others.map((p) => p.key) : [];
  }

  // After a command: Enter starts it.
  let startBtn: HTMLButtonElement | undefined = $state();
  onMount(() => startBtn?.focus());

  function choose(g: Game) {
    picked = g;
    how = options(g);
    everyone(g);
    error = null;
  }

  function toggle(key: string) {
    if (who.includes(key)) who = who.filter((k) => k !== key);
    // Against one: another tap changes who.
    else who = picked!.max === 2 ? [key] : [...who, key];
  }

  async function start() {
    if (!picked || busy || !fits) return;
    if (how.mode === "adults" && !games.adults) {
      asking = true;
      return;
    }
    busy = true;
    error = null;
    try {
      const me = app.me?.key;
      if (!me) throw "Update YaKluu on your computer to play.";
      await games.begin(chat, picked, how, [me, ...(group ? who : [contact!.key])]);
    } catch (e) {
      error = errText(e);
    }
    busy = false;
  }
</script>

{#snippet tile(g: Game)}
  <button class="tile" onclick={() => choose(g)}>
    <GameIcon id={g.id} size={44} />
    <span class="t"><span class="n">{g.name}</span><span class="b">{g.blurb}</span></span>
  </button>
{/snippet}

<Modal title={picked ? picked.name : "Games"} {onclose} width={picked ? 460 : 720}>
  {#if asking}
    <p>These questions are flirty and spicy, and only for adults. Everyone who plays is asked this once.</p>
    <div class="end">
      <button class="btn ghost" onclick={() => (asking = false)}>Not now</button>
      <button class="btn primary" onclick={() => { games.allowAdults(); asking = false; start(); }}>I'm 18 or older, and I want them</button>
    </div>
  {:else if picked}
    <div class="about"><GameIcon id={picked.id} size={64} /><p>{picked.blurb}.{#if picked.live} You all have to be here at the same time.{/if}</p></div>
    {#each picked.options ?? [] as o (o.key)}
      <div class="opt" role="radiogroup" aria-label={o.label}>
        <span class="lab">{o.label}</span>
        <div class="vals">
          {#each o.values as [v, label] (v)}
            <button class="chip" role="radio" aria-checked={how[o.key] === v} onclick={() => (how = { ...how, [o.key]: v })}>{label}</button>
          {/each}
        </div>
      </div>
    {/each}
    {#if group}
      <div class="opt" role="group" aria-label="Who plays">
        <span class="lab">{picked.max === 2 ? "Against" : "With"}</span>
        <div class="vals">
          {#each others as p (p.key)}
            <button class="chip who" aria-pressed={who.includes(p.key)} onclick={() => toggle(p.key)}>
              <Avatar name={app.person(p).name} src={app.person(p).avatar_b64} size={20} /> {app.person(p).name}
            </button>
          {/each}
        </div>
      </div>
      {#if !fits}<p class="hint">{people < picked.min ? "Pick someone to play with." : `Up to ${picked.max} can play, you included.`}</p>{/if}
    {/if}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="end">
      <button class="btn ghost" onclick={() => (picked = null)}><Icon name="back" size={15} /> All games</button>
      <button class="btn go" bind:this={startBtn} disabled={busy || !fits} onclick={start}>Start</button>
    </div>
  {:else}
    <input class="search" bind:value={q} placeholder="Find a game" aria-label="Find a game"
      onkeydown={(e) => e.key === "Enter" && shown?.length && choose(shown[0])} />
    {#if shown}
      <div class="tiles">{#each shown as g (g.id)}{@render tile(g)}{/each}</div>
      {#if !shown.length}<p class="hint">No game like that. Try “word”, “cards” or “chess”.</p>{/if}
    {:else}
      {#each CATEGORIES as [cat, name] (cat)}
        <h3>{name}</h3>
        <div class="tiles">{#each GAMES.filter((g) => g.cat === cat) as g (g.id)}{@render tile(g)}{/each}</div>
      {/each}
      <p class="hint">Or type a slash in the message box: <b>/chess</b>, <b>/flip</b>, <b>/roll 2d6</b>.</p>
    {/if}
  {/if}
</Modal>

<style>
  .search { width: 100%; background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 9px 12px; margin-top: 8px; }
  h3 { margin: 18px 0 8px; font-size: 12px; font-weight: 600; color: var(--muted); }
  .tiles { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 8px; margin-top: 10px; }
  .tile { display: flex; align-items: center; gap: 11px; text-align: left; background: var(--panel2); border: 1px solid transparent; border-radius: 13px; padding: 9px;
    transition: background-color 120ms ease, transform 120ms ease; }
  .tile:hover { background: var(--hover); transform: translateY(-1px); }
  .t { display: flex; flex-direction: column; min-width: 0; }
  .n { font-weight: 600; }
  .b { font-size: 12px; color: var(--muted); line-height: 1.3; }
  .about { display: flex; align-items: center; gap: 14px; margin: 8px 0 16px; }
  .about p { margin: 0; color: var(--muted); }
  .opt { margin: 14px 0; }
  .lab { display: block; font-size: 12px; color: var(--muted); margin-bottom: 6px; }
  .vals { display: flex; flex-wrap: wrap; gap: 7px; }
  .chip { display: inline-flex; align-items: center; gap: 6px; background: var(--panel2); border: 1px solid var(--line); border-radius: 999px; padding: 6px 14px; transition: background-color 120ms ease; }
  .chip:hover { background: var(--hover); }
  .chip[aria-checked="true"], .chip[aria-pressed="true"] { background: var(--accent2); border-color: var(--accent2); color: #fff; }
  .chip.who { padding-left: 7px; }
  .end { display: flex; justify-content: flex-end; gap: 10px; margin-top: 20px; }
  .hint { color: var(--dim); font-size: 13px; }
</style>
