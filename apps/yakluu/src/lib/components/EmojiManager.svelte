<script lang="ts">
  import Icon from "./Icon.svelte";
  import { onMount } from "svelte";
  import { api, errText } from "../api";
  import type { EmojiRef } from "../types";
  import CustomEmoji from "./CustomEmoji.svelte";

  // Settings → Emoji: my own emoji. Every change applies at once, for both people.
  let list = $state<EmojiRef[]>([]);
  let error = $state<string | null>(null);
  let adding = $state(false);

  async function load() {
    try {
      list = await api.myEmojis();
    } catch (e) {
      error = errText(e);
    }
  }
  onMount(load);

  async function add() {
    error = null;
    adding = true;
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const picked = await open({
        multiple: true, directory: false, title: "Add emoji",
        filters: [{ name: "Pictures", extensions: ["png", "jpg", "jpeg", "gif", "webp"] }],
      });
      if (picked) await api.emojiAdd(Array.isArray(picked) ? picked : [picked]);
    } catch (e) {
      error = errText(e);
    } finally {
      adding = false;
    }
    // Also after a failure: the files before the bad one were added.
    await load();
  }

  async function rename(e: Event, name: string) {
    const input = e.currentTarget as HTMLInputElement;
    if (input.value.trim() === name) return;
    error = null;
    try {
      await api.emojiRename(name, input.value);
      await load();
    } catch (err) {
      error = errText(err);
      input.value = name;
    }
  }

  async function remove(name: string) {
    error = null;
    try {
      await api.emojiRemove(name);
      await load();
    } catch (e) {
      error = errText(e);
    }
  }

  function key(e: KeyboardEvent) {
    // Enter saves the name, not all of Settings.
    if (e.key === "Enter") {
      e.preventDefault();
      (e.currentTarget as HTMLInputElement).blur();
    }
  }
</script>

<div class="emojis" role="group" aria-label="Your emoji">
  <div class="head">
    <span class="label">Your emoji{list.length ? ` (${list.length})` : ""}</span>
    <button type="button" class="btn" disabled={adding} onclick={add}>{adding ? "Adding…" : "Add emoji"}</button>
  </div>
  <p class="note">PNG, JPEG, GIF or WebP pictures. Both of you can use them in messages and reactions.</p>
  {#if list.length}
    <ul>
      {#each list as e (e.name)}
        <li>
          <span class="pic"><CustomEmoji name={e.name} hash={e.hash} size="28px" /></span>
          <input value={e.name} maxlength="28" aria-label="Name of {e.name}" spellcheck="false" autocapitalize="off"
            onchange={(ev) => rename(ev, e.name)} onkeydown={key} />
          <button type="button" class="x" aria-label="Delete {e.name}" title="Delete" onclick={() => remove(e.name)}><Icon name="close" size={14} /></button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if error}<div class="error" role="alert">{error}</div>{/if}
</div>

<style>
  .emojis { display: flex; flex-direction: column; gap: 6px; border-top: 1px solid var(--line); padding-top: 14px; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 12px; }
  .note { margin: 0; color: var(--dim); font-size: 12px; }
  ul { list-style: none; margin: 4px 0 0; padding: 0; max-height: 220px; overflow-y: auto; display: flex; flex-direction: column; gap: 4px; }
  li { display: flex; align-items: center; gap: 10px; background: var(--panel2); border-radius: 8px; padding: 4px 8px; }
  .pic { width: 28px; height: 28px; flex: none; overflow: hidden; font-size: 10px; }
  input { flex: 1; min-width: 0; background: transparent; border: 1px solid transparent; border-radius: 6px; color: var(--text);
    padding: 4px 6px; font: inherit; font-size: 13px; outline: none; }
  input:hover { border-color: var(--line); }
  input:focus { border-color: var(--accent); }
  .x { background: none; border: 0; color: var(--muted); font-size: 13px; padding: 4px 6px; border-radius: 6px; flex: none; }
  .x:hover { color: var(--bad); }
</style>
