<script lang="ts">
  import { api, errText } from "../api";
  import { app, MAX_PEOPLE } from "../app.svelte";
  import Avatar from "./Avatar.svelte";
  import Modal from "./Modal.svelte";

  let name = $state("");
  let picked = $state<string[]>([]);
  let error = $state<string | null>(null);
  let busy = $state(false);
  const full = $derived(picked.length >= MAX_PEOPLE - 1);

  async function create(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    busy = true;
    try {
      const g = await api.groupCreate(name.trim(), picked);
      app.putGroup(g);
      app.closeModal();
      app.select(g.id);
    } catch (err) {
      error = errText(err);
    } finally {
      busy = false;
    }
  }
</script>

<Modal title="New group" onclose={() => app.closeModal()} width={440}>
  <form onsubmit={create}>
    <label class="field">Name
      <input bind:value={name} maxlength="50" placeholder="What it's about" autocomplete="off" />
    </label>
    <fieldset>
      <legend>Who's in it</legend>
      <div class="people">
        {#each app.contacts as c (c.key)}
          <label class="person">
            <Avatar name={c.name} src={c.avatar_b64} size={28} />
            <span class="n">{c.name}</span>
            <input type="checkbox" bind:group={picked} value={c.key} disabled={full && !picked.includes(c.key)} />
          </label>
        {/each}
      </div>
    </fieldset>
    <p class="hint">Up to {MAX_PEOPLE} people, you included. They can write to each other here even if they aren't contacts.</p>
    {#if error}<div class="error" role="alert">{error}</div>{/if}
    <div class="actions">
      <button type="button" class="btn ghost" onclick={() => app.closeModal()}>Cancel</button>
      <button class="btn primary" disabled={busy || !name.trim() || !picked.length}>Create group</button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 14px; }
  fieldset { border: 0; padding: 0; margin: 0; min-width: 0; }
  legend { color: var(--muted); font-size: 12px; padding: 0 0 6px; }
  .people { max-height: 260px; overflow-y: auto; border: 1px solid var(--line); border-radius: 10px; padding: 4px; }
  .person { display: flex; align-items: center; gap: 10px; padding: 7px 8px; border-radius: 8px; cursor: pointer; }
  .person:hover { background: rgba(255, 255, 255, 0.04); }
  .n { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  input[type="checkbox"] { width: 17px; height: 17px; accent-color: var(--accent2); flex: none; margin: 0; }
  .hint { color: var(--dim); font-size: 12px; margin: 0; }
  .actions { display: flex; justify-content: flex-end; gap: 10px; }
</style>
