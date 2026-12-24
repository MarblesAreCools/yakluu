<script lang="ts">
  import { api, errText } from "../api";
  import { app } from "../app.svelte";
  import { vault } from "../vault.svelte";
  import Modal from "./Modal.svelte";

  let { paths, contact, onclose, onadded }: {
    paths: string[];
    contact: string | null;
    onclose: () => void;
    /** These are in. More may have been dropped here meanwhile. */
    onadded: (paths: string[]) => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let who = $state(contact ?? (app.contacts.length === 1 ? app.contacts[0].key : ""));
  let folder = $state("");
  let note = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  const base = (p: string) => p.split(/[\\/]/).filter(Boolean).at(-1) ?? p;
  const names = $derived(paths.map(base));
  const what = $derived(names.length === 1 ? names[0] : `${names.length} items`);
  /** Folders already used with this person, to pick again. */
  const folders = $derived([...new Set(vault.items.filter((i) => i.mine && i.contact === who && i.folder).map((i) => i.folder))].sort());

  async function add(e: SubmitEvent) {
    e.preventDefault();
    if (!who || busy) return;
    busy = true;
    error = null;
    const sent = $state.snapshot(paths);
    try {
      const r = await api.vaultAdd(who, sent, folder.trim(), note.trim());
      const files = (n: number) => (n === 1 ? "1 file" : `${n} files`);
      const same = r.skipped ? `${files(r.skipped)} already there` : "";
      app.showToast(r.added ? `Added ${files(r.added)} for ${app.contact(who)?.name}${same && ` (${same})`}` : same ? `Nothing new: ${same}` : "Those folders are empty");
      onadded(sent);
    } catch (e) {
      error = errText(e);
    } finally {
      busy = false;
    }
  }
</script>

<!-- While it's copying there's nothing to cancel: closing would only hide it. -->
<Modal title="Add {what} to the vault" onclose={() => !busy && onclose()} width={460}>
  <form onsubmit={add}>
    <ul class="names">
      {#each names.slice(0, 6) as n}<li>{n}</li>{/each}
      {#if names.length > 6}<li class="more">and {names.length - 6} more</li>{/if}
    </ul>
    <label class="field">For
      <select bind:value={who} disabled={busy}>
        {#if !who}<option value="" disabled>Pick a person</option>{/if}
        {#each app.contacts as c (c.key)}<option value={c.key}>{c.name}</option>{/each}
      </select>
    </label>
    <label class="field">Folder (optional)
      <input bind:value={folder} list="vault-folders" maxlength="200" placeholder="Map/v2" autocomplete="off" spellcheck="false" disabled={busy} />
    </label>
    <datalist id="vault-folders">{#each folders as f}<option value={f}></option>{/each}</datalist>
    <label class="field">Note (optional)
      <input bind:value={note} maxlength="500" placeholder="What changed?" autocomplete="off" disabled={busy} />
    </label>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="actions">
      <button type="button" class="btn ghost" onclick={onclose} disabled={busy}>Cancel</button>
      <button class="btn primary" disabled={!who || busy}>{busy ? "Adding…" : "Add"}</button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 14px; margin-top: 8px; }
  .names { list-style: none; margin: 0; padding: 8px 12px; background: var(--panel2); border-radius: 8px; font-size: 13px; max-height: 150px; overflow: auto; }
  .names li { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .more { color: var(--muted); }
  select { font: inherit; font-size: 14px; color: var(--text); background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; padding: 9px 10px; }
  .error { margin: 0; }
  .actions { display: flex; justify-content: flex-end; gap: 10px; }
</style>
