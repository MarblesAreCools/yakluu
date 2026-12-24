<script lang="ts">
  // A game on screen, over the chat's messages.
  import { onMount } from "svelte";
  import { fade, fly } from "svelte/transition";
  import { errText } from "../api";
  import { app } from "../app.svelte";
  import { attempt } from "../games/engine";
  import { games, statusText } from "../games/games.svelte";
  import { gameOf, options } from "../games/list";
  import { d } from "../motion.svelte";
  import type { MessageView } from "../types";
  import Avatar from "./Avatar.svelte";
  import GameIcon from "./GameIcon.svelte";
  import Icon from "./Icon.svelte";

  let { m, latest, onclose, onlatest }: { m: MessageView; /** Something they just said. */ latest: { name: string; text: string } | null; onclose: () => void; /** To where they said it: the chat, or a new game. */ onlatest: () => void } = $props();
  $effect(() => games.load(m));
  const v = $derived(games.view(m));
  const played = $derived(v?.played ?? null);
  const def = $derived(v?.def);
  let Board = $state<import("svelte").Component<any> | null>(null);
  let error = $state<string | null>(null);
  let sending = $state(false);
  let sure = $state(false);
  // svelte-ignore state_referenced_locally
  const live = games.live(v!);
  // svelte-ignore state_referenced_locally
  const keep = games.keep(m.id);
  let box: HTMLElement | undefined = $state();

  onMount(() => {
    box?.focus();
    gameOf(v?.start.g)?.board().then((b) => (Board = b.default), () => (error = "Couldn't open the game. Close it and try again."));
  });

  const adult = $derived(v?.start.opt.mode === "adults" && !games.adults);
  const person = (seat: number) => {
    const key = v!.start.players[seat];
    if (key === app.me?.key) return { name: "You", avatar_b64: app.me?.avatar_b64 ?? null, away: false };
    const p = app.contact(key) ?? app.groups.find((g) => g.id === m.contact)?.members.find((x) => x.key === key);
    return { name: v!.names[seat], avatar_b64: p?.avatar_b64 ?? null, away: !p || p.state === "offline" || p.state === "connecting" };
  };
  const away = $derived(def?.live && v && !played?.result ? v.names.filter((_, i) => person(i).away) : []);

  async function play(move: unknown): Promise<boolean> {
    if (!v?.played || sending || v.me < 0) return false;
    const loaded = await def!.rules();
    if (move !== "quit" && attempt(loaded.rules, v.played.state, v.me, move) === null) return false;
    sending = true;
    error = null;
    try {
      await games.move(v, move);
      return true;
    } catch (e) {
      error = errText(e);
      return false;
    } finally {
      sending = false;
      sure = false;
    }
  }

  async function again() {
    if (!v || !def || sending) return;
    sending = true;
    error = null;
    try {
      const players = v.start.players;
      await games.begin(m.contact, def, options(def, v.start.opt), players, players[1]);
    } catch (e) {
      error = errText(e);
    }
    sending = false;
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === "Escape" && !e.defaultPrevented && !app.modal && !games.picking) {
      e.preventDefault();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={keydown} />

{#if v}
  <section class="view" bind:this={box} tabindex="-1" aria-label={def?.name ?? "Game"} transition:fade={{ duration: d(140) }}>
    <header>
      <GameIcon id={v.start.g} size={34} />
      <div class="ti"><h2>{def?.name ?? "A new game"}</h2><span class="st" class:mine={played?.turn.includes(v.me)} class:won={played?.result?.win.includes(v.me)} role="status">{statusText(v)}</span></div>
      {#if played && v.me >= 0}
        {#if played.result && adult}<!-- They haven't asked for these. -->{:else if played.result}<button class="btn go" disabled={sending} onclick={again}>Play again</button>
        {:else if v.names.length === 2 && def?.cat !== "party"}
          <button class="btn ghost" class:danger={sure} disabled={sending} onclick={() => (sure ? play("quit") : (sure = true))} onblur={() => (sure = false)}>{sure ? "Sure?" : "Give up"}</button>
        {/if}
      {/if}
      <button class="x" aria-label="Back to the chat" title="Back to the chat" onclick={onclose}><Icon name="close" size={18} /></button>
    </header>
    <div class="players">
      {#each v.names as name, i (v.start.players[i])}
        {@const p = person(i)}
        <div class="p" class:on={played?.turn.includes(i)} class:away={p.away} style:--c="var(--p{i})" title={p.away ? `${name} isn't online` : name}>
          <Avatar {name} src={p.avatar_b64} size={22} /><span>{name}</span>{#if v.score}<b>{v.score[i]}</b>{/if}
        </div>
      {/each}
    </div>
    {#if error}<div class="error" role="alert">{error}</div>{/if}
    <div class="stage">
      {#if !def}
        <p class="note">This game is newer than your YaKluu. Update it to play.</p>
      {:else if adult}
        <div class="note">
          <p>These questions are flirty and spicy, and only for adults.</p>
          <button class="btn primary" onclick={() => games.allowAdults()}>I'm 18 or older, and I want them</button>
          <button class="btn ghost" onclick={onclose}>Not now</button>
        </div>
      {:else if away.length}
        <p class="note">{away.join(" and ")} {away.length === 1 ? "isn't" : "aren't"} online. This one needs you all here at the same time.</p>
      {:else if played && Board}
        <Board s={played.state} me={v.me} names={v.names} start={v.start} turn={v.me >= 0 && !sending && played.turn.includes(v.me)} over={played.result} {play} {live} {keep} />
      {/if}
    </div>
    {#if latest}
      <button class="said" transition:fly={{ y: 10, duration: d(160) }} onclick={onlatest}><b>{latest.name}</b> {latest.text}</button>
    {/if}
  </section>
{/if}

<style>
  /* Each seat's color, for the boards too. */
  .view { --p0: #6c8cff; --p1: #ff7a6b; --p2: #3fcf8e; --p3: #f2b84b; --p4: #b98cff; --p5: #4fd0e0; --p6: #ff8fc8; --p7: #c3d14b; --p8: #ff9f45; --p9: #a0a7b6;
    position: absolute; inset: 0; z-index: 4; display: flex; flex-direction: column; background: var(--bg); outline: none; }
  header { display: flex; align-items: center; gap: 11px; padding: 10px 14px 8px; }
  .ti { flex: 1; min-width: 0; }
  h2 { margin: 0; font-size: 16px; line-height: 1.2; }
  .st { font-size: 13px; color: var(--muted); display: block; min-height: 1.45em; }
  .st.mine, .st.won { color: var(--ok); font-weight: 600; }
  .x { background: none; border: 0; color: var(--muted); padding: 6px; border-radius: 8px; }
  .x:hover { background: var(--panel2); color: var(--text); }
  .players { display: flex; gap: 6px; padding: 0 14px 8px; overflow-x: auto; flex: none; }
  .p { display: flex; align-items: center; gap: 7px; flex: none; background: var(--panel); border: 1.5px solid transparent; border-radius: 999px; padding: 3px 12px 3px 4px; font-size: 13px; }
  .p b { font-variant-numeric: tabular-nums; }
  .p span { max-width: 130px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; border-bottom: 2px solid var(--c); }
  .p.on { border-color: var(--ok); }
  .p.away { opacity: 0.6; }
  .error { padding: 0 14px 6px; }
  /* Boards size themselves by it: cqw and cqh. */
  .stage { flex: 1; min-height: 0; container-type: size; display: grid; place-items: center; grid-template-columns: minmax(0, 1fr); overflow: auto; padding: 4px 12px 12px; }
  .note { color: var(--muted); text-align: center; max-width: 380px; }
  .said { position: absolute; left: 14px; bottom: 10px; max-width: calc(100% - 28px); background: var(--bubble); border: 1px solid var(--line); border-radius: 14px; padding: 7px 13px;
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis; box-shadow: 0 6px 20px rgba(0, 0, 0, 0.4); text-align: left; }
  @media (max-width: 600px) {
    header { padding: 8px 10px 6px; } .players { padding: 0 10px 6px; } .stage { padding: 2px 8px 8px; }
  }
</style>
