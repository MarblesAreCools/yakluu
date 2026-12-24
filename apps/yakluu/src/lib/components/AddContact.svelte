<script lang="ts">
  import { api, errText } from "../api";
  import { app } from "../app.svelte";
  import type { ContactView } from "../types";
  import Modal from "./Modal.svelte";

  let code = $state(app.addCode);
  app.addCode = "";
  let nickname = $state("");
  let error = $state<string | null>(null);
  let busy = $state(false);
  let copied = $state<string | null>(null);
  let added = $state<ContactView | null>(null);

  async function copy() {
    try {
      await navigator.clipboard.writeText(app.me?.code ?? "");
      copied = "Copied!";
    } catch {
      copied = "Couldn't copy. Select the code and copy it yourself.";
    }
    setTimeout(() => (copied = null), 2500);
  }

  async function add(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    busy = true;
    try {
      const r = await api.addContact(code.trim(), nickname.trim() || null);
      app.addContact(r.contact);
      added = r.contact;
    } catch (err) {
      error = errText(err);
    } finally {
      busy = false;
    }
  }

  function close() {
    app.closeModal();
  }

  function done() {
    if (added) app.select(added.key);
    close();
  }
</script>

<Modal title="Add a contact" onclose={close}>
  {#if !added}
    <p class="sub">Send your code to them another way (text, email, in person) and paste theirs below.</p>
    <div class="label">Your contact code</div>
    <div class="code">{app.me?.code}</div>
    <div class="row">
      <button class="btn" onclick={copy}>Copy my code</button>
      {#if copied}<span class="copied">{copied}</span>{/if}
    </div>
    <form onsubmit={add}>
      <label class="field">Their code
        <input bind:value={code} placeholder="yakluu:…" autocomplete="off" spellcheck="false" />
      </label>
      <label class="field">Nickname <span class="opt">(optional)</span>
        <input bind:value={nickname} maxlength="32" placeholder="What you call them" />
      </label>
      {#if error}<div class="error" role="alert">{error}</div>{/if}
      <div class="actions">
        <button type="button" class="btn ghost" onclick={close}>Cancel</button>
        <button class="btn primary" disabled={busy || !code.trim()}>Add</button>
      </div>
    </form>
  {:else}
    <div class="safety">
      <div class="title">Compare safety numbers with {added.name}</div>
      <div class="nums">{added.safety_number}</div>
      <p>Read these out loud on a call or check them in person. If they match on both screens, nobody swapped your codes.</p>
    </div>
    <div class="actions">
      <button class="btn ghost" onclick={() => (error = "Don't send anything yet. Ask them to send their code again a different way and compare again.")}>They don't match</button>
      <button class="btn go" onclick={done}>They match</button>
    </div>
    {#if error}<div class="error" role="alert">{error}</div>{/if}
  {/if}
</Modal>

<style>
  .sub { color: var(--muted); margin: 0 0 16px; }
  .label { color: var(--muted); font-size: 12px; margin-bottom: 6px; }
  .row { display: flex; align-items: center; gap: 10px; margin: 10px 0 18px; }
  .copied { color: var(--ok); font-size: 12px; }
  form { display: flex; flex-direction: column; gap: 12px; border-top: 1px solid var(--line); padding-top: 16px; }
  .opt { color: var(--dim); }
  .actions { display: flex; justify-content: flex-end; gap: 10px; margin-top: 14px; }
  .safety { background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 14px; margin-top: 8px; }
  .title { font-weight: 600; }
  .nums { font: 20px ui-monospace, SFMono-Regular, Menlo, monospace; letter-spacing: 2px; margin: 8px 0; color: var(--accent); }
  .safety p { margin: 0; color: var(--muted); font-size: 12px; }
</style>
