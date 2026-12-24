<script lang="ts">
  // A game in the chat: what it is, how it stands, and the way in.
  import { games, statusText } from "../games/games.svelte";
  import type { MessageView } from "../types";
  import GameIcon from "./GameIcon.svelte";

  let { m, onplay }: { m: MessageView; onplay: () => void } = $props();
  $effect(() => games.load(m));
  const v = $derived(games.view(m));
  const mine = $derived(!!v?.played && !v.def?.live && v.me >= 0 && v.played.turn.includes(v.me));
  const over = $derived(!!v?.played?.result);
  const how = $derived.by(() => {
    if (!v?.def?.options) return "";
    return v.def.options.map((o) => o.values.find(([x]) => x === v.start.opt[o.key]) && `${o.label}: ${o.values.find(([x]) => x === v.start.opt[o.key])![1]}`).filter(Boolean).join(" · ");
  });
</script>

{#if v}
  <button class="game" class:mine class:over onclick={onplay} disabled={!v.def}>
    <GameIcon id={v.start.g} size={46} />
    <span class="t">
      <span class="n">{v.def?.name ?? "A new game"}</span>
      {#if how}<span class="how">{how}</span>{/if}
      <span class="st">{statusText(v)}{#if v.score && v.names.length === 2}{" · "}{v.score[0]} : {v.score[1]}{/if}</span>
    </span>
    {#if v.def}<span class="go">{over ? "Look" : mine ? "Play" : "Open"}</span>{/if}
  </button>
{:else}{m.body}{/if}

<style>
  .game { display: flex; align-items: center; gap: 12px; text-align: left; background: rgba(0, 0, 0, 0.18); border: 1px solid rgba(255, 255, 255, 0.08);
    border-radius: 13px; padding: 10px 12px; margin: 2px -5px; min-width: min(300px, 100%); max-width: calc(100% + 10px); transition: background-color 120ms ease, transform 120ms ease; }
  .game:not(:disabled):hover { background: rgba(0, 0, 0, 0.3); }
  .game:not(:disabled):active { transform: scale(0.985); }
  .t { display: flex; flex-direction: column; min-width: 0; flex: 1; }
  .n { font-weight: 650; font-size: 15px; }
  .how { font-size: 12px; opacity: 0.7; }
  .st { font-size: 13px; opacity: 0.85; min-height: 1.45em; }
  .mine .st { color: #7ff0bd; font-weight: 600; opacity: 1; }
  .go { flex: none; border-radius: 999px; padding: 5px 13px; font-size: 13px; font-weight: 600; background: rgba(255, 255, 255, 0.12); }
  .mine .go { background: var(--ok); color: #06281a; }
</style>
