<script lang="ts">
  import Icon from "./Icon.svelte";
  import { slide } from "svelte/transition";
  import { app } from "../app.svelte";
  import { d } from "../motion.svelte";
  import { sizeText } from "../media";
  import type { LiveFolder, VaultItem } from "../types";
  import { vault, type VaultFile as File } from "../vault.svelte";
  import VaultFile from "./VaultFile.svelte";

  let { rows, files, onopen, onedit, onkeep, onstop, onrelease, onget, onsave, ondownload, onremove }: {
    /** One of theirs, or one of mine with a row for each person. */
    rows: LiveFolder[];
    files: File[];
    onopen: (l: LiveFolder) => void;
    onedit: (l: LiveFolder, canEdit: boolean) => void;
    onkeep: (l: LiveFolder) => void;
    onstop: (l: LiveFolder) => void;
    onrelease: (l: LiveFolder) => void;
    onget: (ids: string[]) => void;
    onsave: (item: VaultItem, pick: boolean) => void;
    ondownload: (item: VaultItem) => void;
    onremove: (items: VaultItem[], old: boolean) => void;
  } = $props();

  const l = $derived(rows[0]);
  const nameOf = (key: string) => app.contact(key)?.name ?? "them";
  let open = $state(false);
  let keeping = $state(false);

  const fileCount = (n: number) => (n === 1 ? "1 file" : `${n} files`);
  // Mine for several people: each has a copy of the list, so show one.
  const shown = $derived(files.filter((f) => f.newest.live === l.id));
  const count = $derived(fileCount(shown.length));
  const left = $derived([...new Set(rows.flatMap((r) => r.left_out))]);
  const waiting = $derived(Math.max(...rows.map((r) => r.waiting)));
  const stuck = $derived([...new Set(rows.flatMap((r) => r.stuck))]);
  const problem = $derived(rows.find((r) => r.problem)?.problem);
  const fresh = $derived(rows.some((r) => vault.fresh.has(r.id)));

  async function keep() {
    keeping = true;
    await onkeep(l);
    keeping = false;
  }
</script>

<li class="entry live" class:bad={!!problem} class:ended={l.ended} aria-label="Live folder {l.name}">
  <div class="line">
    <button class="folder" aria-expanded={open} aria-label="{open ? 'Hide' : 'Show'} the files in {l.name}" onclick={() => (open = !open)}>
      <span class="icon" aria-hidden="true"><Icon name={open ? "opened" : "folder"} size={20} /><i></i></span>
      <span class="t">
        <span class="name">{l.name}{#if !l.ended}<b class="tag">Live</b>{/if}{#if fresh}<b class="new">New</b>{/if}</span>
        <span class="meta">
          {[l.mine ? "Your folder" : `From ${nameOf(l.contact)}`, l.mine || l.ended ? "" : l.can_edit ? "You can edit" : "You can view", count,
            shown.length ? sizeText(shown.reduce((n, f) => n + f.newest.size, 0)) : ""].filter(Boolean).join(" · ")}
        </span>
        {#if l.root}<span class="meta path" title={l.root}>{l.root}</span>{/if}
      </span>
    </button>
    {#if l.root}
      <button class="btn small" onclick={() => onopen(l)}>Open folder</button>
      {#if !l.mine && !l.ended}<button class="act" aria-label="Stop keeping it here" title="Stop keeping it here" onclick={() => onstop(l)}><Icon name="close" size={15} /></button>{/if}
    {:else}
      <button class="btn primary small" disabled={keeping} title="A folder on this computer that follows {nameOf(l.contact)}'s" onclick={keep}>Keep on this computer</button>
    {/if}
  </div>
  {#if l.ended}
    <div class="note ask">
      <span>{nameOf(l.contact)} stopped sharing this folder. Your copy is still here, but no longer kept up to date.</span>
      <button class="btn small" onclick={() => onstop(l)}>Got it</button>
    </div>
  {:else if l.held}
    <div class="note ask">
      <span>{nameOf(l.contact)} lets you edit now. What you changed here before stays on this computer until you send it. Files of theirs you deleted come back.</span>
      <button class="btn small" onclick={() => onrelease(l)}>Send my changes</button>
    </div>
  {:else if l.root && !l.mine && l.can_edit}
    <div class="note">What you change or delete here happens in {nameOf(l.contact)}'s folder too</div>
  {/if}
  {#if problem}<div class="note warn">⚠ {problem}</div>{/if}
  {#if waiting}<div class="note">{waiting === 1 ? "1 change" : `${waiting} changes`} on {waiting === 1 ? "its" : "their"} way</div>{/if}
  {#if stuck.length}
    <div class="note ask">
      <span>{fileCount(stuck.length)} didn't come by {stuck.length === 1 ? "itself" : "themselves"}: too big, too little space, or something went wrong</span>
      <button class="btn small" onclick={() => onget(stuck)}>Download {fileCount(stuck.length)}</button>
    </div>
  {/if}
  {#if left.length}
    <div class="note" title="{left.slice(0, 20).join('\n')}{left.length > 20 ? '\n…' : ''}">
      {fileCount(left.length)} can't be shared (too big, a link, or a name not every computer can keep)
    </div>
  {/if}
  {#if l.mine}
    <ul class="people" aria-label="Shared with">
      {#each rows as r (r.id)}
        <li>
          <span class="person">{nameOf(r.contact)}</span>
          <select aria-label="{nameOf(r.contact)} can" value={r.can_edit ? "edit" : "view"} onchange={(e) => onedit(r, e.currentTarget.value === "edit")}>
            <option value="view">Can view</option>
            <option value="edit">Can edit</option>
          </select>
          <button class="act" aria-label="Stop sharing with {nameOf(r.contact)}" title="Stop sharing with {nameOf(r.contact)}" onclick={() => onstop(r)}><Icon name="close" size={13} /></button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if open}
    <ul class="inside" aria-label="Files in {l.name}" transition:slide={{ duration: d(180) }}>
      {#each shown as f (f.key)}
        <VaultFile file={f} inside={l.name} {onsave} {ondownload} onremove={l.mine || (l.root && !f.newest.gone) ? undefined : onremove} />
      {:else}
        <li class="none">Nothing in it yet.</li>
      {/each}
    </ul>
  {/if}
</li>

<style>
  .live { list-style: none; border-color: #2f3b57 !important; background: linear-gradient(180deg, rgba(110, 139, 255, 0.07), transparent 60px), var(--panel) !important; }
  .live.bad { border-color: rgba(239, 100, 97, 0.45) !important; }
  .line { display: flex; align-items: center; gap: 6px; }
  .folder { flex: 1; min-width: 0; display: flex; align-items: center; gap: 12px; background: none; border: 0; padding: 0; text-align: left; border-radius: 9px; }
  .icon { color: var(--accent); position: relative; font-size: 20px; width: 38px; height: 38px; display: grid; place-items: center; background: var(--panel2); border-radius: 9px; flex: none; }
  .icon i { position: absolute; right: -2px; bottom: -2px; width: 10px; height: 10px; border-radius: 50%; background: var(--ok); border: 2px solid var(--panel); }
  .bad .icon i { background: var(--bad); }
  .t { flex: 1; min-width: 0; display: block; }
  .name { font-weight: 600; display: flex; align-items: center; gap: 8px; overflow-wrap: anywhere; }
  .tag, .new { font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.5px; border-radius: 999px; padding: 1px 7px; flex: none; }
  .tag { color: var(--ok); background: rgba(63, 207, 142, 0.13); }
  .new { color: #fff; background: var(--accent2); }
  .meta { color: var(--muted); font-size: 12px; display: block; }
  .path { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--dim); }
  .small { padding: 5px 11px; font-size: 13px; flex: none; }
  .act { display: grid; place-items: center; background: none; border: 0; border-radius: 8px; width: 30px; height: 30px; font-size: 13px; opacity: 0.7; flex: none; transition: background-color 120ms ease, opacity 120ms ease; }
  .act:hover, .act:focus-visible { background: var(--panel2); opacity: 1; }
  .note { margin: 6px 0 0 50px; font-size: 12px; color: var(--muted); }
  .ask { display: flex; align-items: center; gap: 12px; color: var(--text); }
  .ask span { flex: 1; min-width: 0; }
  .ended .icon i { background: var(--dim); }
  .warn { color: #f5a3a1; }
  .people { list-style: none; margin: 8px 0 0 50px; padding: 0; display: flex; flex-wrap: wrap; gap: 6px; }
  .people li { display: flex; align-items: center; gap: 4px; background: var(--panel2); border-radius: 999px; padding: 1px 3px 1px 12px; font-size: 13px; }
  .person { max-width: 160px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .people select { font: inherit; font-size: 12px; color: var(--muted); background: var(--panel2); border: 0; padding: 4px 2px; border-radius: 6px; }
  .people .act { width: 26px; height: 26px; border-radius: 50%; font-size: 11px; }
  .people .act:hover { background: #2a2f3a; }
  .inside { list-style: none; margin: 8px 0 0 18px; padding: 0 0 0 14px; border-left: 2px solid var(--line); display: flex; flex-direction: column; gap: 10px; }
  .none { color: var(--muted); font-size: 13px; }
</style>
