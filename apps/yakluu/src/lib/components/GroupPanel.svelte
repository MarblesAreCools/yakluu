<script lang="ts">
  import { untrack } from "svelte";
  import { slide } from "svelte/transition";
  import { api, errText } from "../api";
  import { app, MAX_PEOPLE } from "../app.svelte";
  import { d } from "../motion.svelte";
  import { isWeb } from "../transport";
  import type { GroupView, PersonView } from "../types";
  import Avatar from "./Avatar.svelte";
  import Modal from "./Modal.svelte";

  let { group, onclose }: { group: GroupView; onclose: () => void } = $props();

  let name = $state(untrack(() => group.name));
  let error = $state<string | null>(null);
  let busy = $state(false);
  /** What's being asked about: taking someone out, or leaving. */
  let asking = $state<PersonView | "leave" | null>(null);

  const STATE: Record<string, string> = { direct: "Online", relay: "Online", connecting: "Connecting…", offline: "Offline" };
  const manage = $derived(!isWeb && group.mine && group.active);
  const others = $derived(app.contacts.filter((c) => !group.members.some((m) => m.key === c.key)));

  async function act(fn: () => Promise<GroupView>): Promise<boolean> {
    error = null;
    busy = true;
    try {
      app.putGroup(await fn());
      return true;
    } catch (e) {
      error = errText(e);
      return false;
    } finally {
      busy = false;
      asking = null;
    }
  }

  async function rename(e: SubmitEvent) {
    e.preventDefault();
    if (await act(() => api.groupRename(group.id, name.trim()))) name = group.name;
  }

  async function yes() {
    const who = asking;
    if (who === "leave") {
      if (await act(() => api.groupLeave(group.id))) onclose();
    } else if (who) await act(() => api.groupRemove(group.id, who.key));
  }

  function addContact(p: PersonView) {
    onclose();
    app.addCode = p.code ?? "";
    app.modal = "add";
  }
</script>

<Modal title={group.name} {onclose} width={440}>
  {#if manage}
    <form onsubmit={rename}>
      <label class="field">Name
        <input bind:value={name} maxlength="50" autocomplete="off" />
      </label>
      <button class="btn" disabled={busy || !name.trim() || name.trim() === group.name}>Rename</button>
    </form>
  {/if}
  <h3>{group.members.length} people</h3>
  <ul class="people">
    {#each group.members as p (p.key)}
      {@const who = app.person(p)}
      <li transition:slide={{ duration: d(160) }}>
        <Avatar name={who.name} src={who.avatar_b64} size={32} presence={p.me ? "me" : p.state} />
        <div class="t">
          <div class="n">{who.name}{#if p.me}<span class="tag">you</span>{/if}{#if p.owner}<span class="tag">made the group</span>{/if}</div>
          <div class="sub">{p.me ? "Online" : STATE[p.state]}</div>
        </div>
        {#if !isWeb && p.code && !app.contact(p.key)}
          <button class="btn small" aria-label="Add {who.name} as a contact" onclick={() => addContact(p)}>Add contact</button>
        {/if}
        {#if manage && !p.me}
          <button class="btn small ghost" aria-label="Remove {who.name}" disabled={busy} onclick={() => (asking = p)}>Remove</button>
        {/if}
      </li>
    {/each}
  </ul>
  {#if manage && others.length}
    <h3>Add people</h3>
    {#if group.members.length >= MAX_PEOPLE}
      <p class="hint">The group is full: {MAX_PEOPLE} people at most.</p>
    {:else}
      <div class="people">
        {#each others as c (c.key)}
          <div class="row" transition:slide={{ duration: d(160) }}>
            <Avatar name={c.name} src={c.avatar_b64} size={32} />
            <span class="t n">{c.name}</span>
            <button class="btn small" aria-label="Add {c.name}" disabled={busy} onclick={() => act(() => api.groupAdd(group.id, [c.key]))}>Add</button>
          </div>
        {/each}
      </div>
      <p class="hint">Someone added sees the messages from then on.</p>
    {/if}
  {/if}
  {#if error}<div class="error" role="alert">{error}</div>{/if}
  {#if asking}
    <div class="ask" role="alert" transition:slide={{ duration: d(160) }}>
      <p>
        {#if asking === "leave"}
          Leave “{group.name}”? You keep the messages you have, but get no new ones.
          {#if group.mine}Nobody else can add or remove people, so the group stays as it is.{/if}
        {:else}
          Remove {app.person(asking).name}? They keep the messages they have, but get no new ones.
        {/if}
      </p>
      <div class="actions">
        <button class="btn ghost" onclick={() => (asking = null)}>Cancel</button>
        <button class="btn danger" disabled={busy} onclick={yes}>{asking === "leave" ? "Leave" : "Remove"}</button>
      </div>
    </div>
  {:else if !isWeb && group.active}
    <div class="actions"><button class="btn ghost leave" onclick={() => (asking = "leave")}>Leave group</button></div>
  {/if}
</Modal>

<style>
  form { display: flex; align-items: flex-end; gap: 8px; margin-bottom: 6px; }
  form .field { flex: 1; min-width: 0; }
  h3 { font-size: 12px; font-weight: 600; color: var(--muted); margin: 14px 0 6px; }
  .people { list-style: none; margin: 0; padding: 4px; max-height: 250px; overflow-y: auto; border: 1px solid var(--line); border-radius: 10px; }
  li, .row { display: flex; align-items: center; gap: 10px; padding: 7px 8px; }
  .t { flex: 1; min-width: 0; }
  .n { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sub { color: var(--muted); font-size: 12px; }
  .tag { font-weight: 500; font-size: 11px; color: var(--muted); background: var(--panel2); border-radius: 999px; padding: 1px 7px; margin-left: 6px; }
  .small { padding: 4px 10px; font-size: 12px; flex: none; }
  .hint { color: var(--dim); font-size: 12px; margin: 6px 0 0; }
  .ask { background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; padding: 12px 14px; margin-top: 14px; }
  .ask p { margin: 0; }
  .actions { display: flex; justify-content: flex-end; gap: 10px; margin-top: 12px; }
  .leave { color: var(--bad); }
</style>
