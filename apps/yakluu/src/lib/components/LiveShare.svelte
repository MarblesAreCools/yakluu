<script lang="ts">
  import Icon from "./Icon.svelte";
  import { api, errText } from "../api";
  import { app } from "../app.svelte";
  import Modal from "./Modal.svelte";

  let { path, contact, onclose }: { path: string; contact: string | null; onclose: () => void } = $props();

  const name = $derived(path.split(/[\\/]/).filter(Boolean).at(-1) ?? path);
  // svelte-ignore state_referenced_locally
  let picked = $state<string[]>(contact ? [contact] : app.contacts.length === 1 ? [app.contacts[0].key] : []);
  let edit = $state<Record<string, boolean>>({});
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function share(e: SubmitEvent) {
    e.preventDefault();
    if (!picked.length || busy) return;
    busy = true;
    error = null;
    try {
      const people = app.contacts.filter((c) => picked.includes(c.key));
      await api.liveShare(path, people.map((c) => [c.key, !!edit[c.key]]));
      app.showToast(`${name} is live for ${people.map((c) => c.name).join(" and ")}`);
      onclose();
    } catch (e) {
      error = errText(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal title="Share {name} live" onclose={() => !busy && onclose()} width={470}>
  <form onsubmit={share}>
    <p class="hint">Whatever you put in this folder, change or delete shows up for them by itself, while both computers are on. No adding, no sending.</p>
    <div class="path" title={path}><Icon name="folder" size={16} /><span>{path}</span></div>
    <ul class="people">
      {#each app.contacts as c (c.key)}
        <li>
          <label><input type="checkbox" bind:group={picked} value={c.key} disabled={busy} /> <span>{c.name}</span></label>
          <select aria-label="{c.name} can" value={edit[c.key] ? "edit" : "view"} disabled={busy || !picked.includes(c.key)}
            onchange={(e) => (edit[c.key] = e.currentTarget.value === "edit")}>
            <option value="view">Can view</option>
            <option value="edit">Can edit</option>
          </select>
        </li>
      {/each}
    </ul>
    <p class="hint small">
      <b>Can view:</b> they get your files; what they change stays with them.
      <b>Can edit:</b> their changes come back into your folder too. What they delete goes to your Trash or Recycle Bin.
      Hidden files like <code>.env</code> and <code>.git</code> are never shared.
    </p>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="actions">
      <button type="button" class="btn ghost" onclick={onclose} disabled={busy}>Cancel</button>
      <button class="btn primary" disabled={!picked.length || busy}>{busy ? "Sharing…" : "Share"}</button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 14px; margin-top: 6px; }
  .hint { color: var(--muted); font-size: 13px; margin: 0; }
  .small { font-size: 12px; line-height: 1.55; }
  .small b { color: var(--text); font-weight: 600; }
  code { font-size: 11px; background: var(--panel2); border-radius: 4px; padding: 1px 4px; }
  .path { display: flex; align-items: center; gap: 9px; color: var(--muted); padding: 9px 12px; background: var(--panel2); border-radius: 9px; font-size: 13px; }
  .path span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .people { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 4px; max-height: 240px; overflow: auto; }
  .people li { display: flex; align-items: center; gap: 12px; min-height: 38px; }
  label { flex: 1; min-width: 0; display: flex; align-items: center; gap: 10px; }
  label span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  input[type="checkbox"] { width: 17px; height: 17px; accent-color: var(--accent2); flex: none; margin: 0; }
  select { font: inherit; font-size: 13px; color: var(--text); background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; padding: 6px 8px; }
  select:disabled { opacity: 0.45; }
  .error { margin: 0; }
  .actions { display: flex; justify-content: flex-end; gap: 10px; }
</style>
