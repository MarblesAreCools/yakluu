<script lang="ts">
  import { onMount } from "svelte";
  import { api, errText } from "../api";
  import type { ExtrasSettings } from "../types";

  // Settings for what reaches out to the web: link previews and GIF search.
  // Each one applies at once and says who sees what.
  const LINK_NOTE =
    "Your computer opens the link to make the preview, so that site sees your internet address. The other person's app doesn't open it.";
  const GIF_NOTE =
    "Searches go to KLIPY, which sees what you search for and your internet address. GIFs you send travel to the other person like photos.";

  let s = $state<ExtrasSettings | null>(null);
  let error = $state<string | null>(null);

  onMount(() => {
    api.extrasSettings().then((v) => (s = v)).catch((e) => (error = errText(e)));
  });

  async function toggle(name: "link_previews" | "gif_search") {
    if (!s) return;
    error = null;
    const on = !s[name];
    try {
      await api.setExtrasSetting(name, on);
      s[name] = on;
    } catch (e) {
      error = errText(e);
    }
  }
</script>

{#if s}
  <div class="extras">
    <div class="switchrow">
      <span id="links-label">Link previews</span>
      <button type="button" class="switch" role="switch" aria-checked={s.link_previews} aria-labelledby="links-label"
        onclick={() => toggle("link_previews")}><span class="knob"></span></button>
    </div>
    <p class="note">{LINK_NOTE}</p>
    {#if s.gif_available}
      <div class="switchrow">
        <span id="gifs-label">GIF search</span>
        <button type="button" class="switch" role="switch" aria-checked={s.gif_search} aria-labelledby="gifs-label"
          onclick={() => toggle("gif_search")}><span class="knob"></span></button>
      </div>
      <p class="note">{GIF_NOTE}</p>
    {/if}
  </div>
{/if}
{#if error}<div class="error" role="alert">{error}</div>{/if}

<style>
  .extras { display: flex; flex-direction: column; gap: 6px; border-top: 1px solid var(--line); padding-top: 14px; }
  .switchrow { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .note { margin: 0 0 6px; color: var(--dim); font-size: 12px; }
  .switch { width: 42px; height: 24px; border-radius: 12px; border: 0; padding: 0; background: #3a4150; position: relative; flex: none;
    transition: background-color 180ms ease; }
  .switch[aria-checked="true"] { background: var(--ok); }
  .knob { position: absolute; top: 3px; left: 3px; width: 18px; height: 18px; border-radius: 50%; background: #fff;
    transition: transform 180ms cubic-bezier(0.3, 0.7, 0.4, 1.2); }
  .switch[aria-checked="true"] .knob { transform: translateX(18px); }
</style>
