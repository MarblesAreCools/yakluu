<script lang="ts">
  // A line to write an answer on. What's typed is kept if the game is closed meanwhile.
  import type { Keep } from "../board";
  let { keep, name, max, placeholder, button = "Send", empty = false, onsay }: {
    keep: Keep; name: string; max: number; placeholder: string; button?: string;
    /** It may be left blank. */
    empty?: boolean; onsay: (text: string) => Promise<boolean>;
  } = $props();
  // svelte-ignore state_referenced_locally
  let text = $state(keep.get<{ name: string; text: string }>("draft")?.name === name ? keep.get<{ text: string }>("draft")!.text : "");
  let busy = $state(false);
  async function say() {
    if (busy || (!empty && !text.trim())) return;
    busy = true;
    if (await onsay(text.trim())) {
      text = "";
      keep.set("draft", null);
    }
    busy = false;
  }
</script>

<form onsubmit={(e) => { e.preventDefault(); say(); }}>
  <input bind:value={text} maxlength={max} {placeholder} aria-label={placeholder} autocomplete="off" oninput={() => keep.set("draft", { name, text })} />
  <button class="btn primary" disabled={busy || (!empty && !text.trim())}>{button}</button>
</form>

<style>
  form { display: flex; gap: 8px; width: 100%; }
  input { flex: 1; min-width: 0; background: var(--panel2); border: 1px solid var(--line); border-radius: 12px; padding: 11px 13px; font-size: 16px; }
</style>
