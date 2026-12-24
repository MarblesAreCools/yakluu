<script lang="ts">
  import Icon from "./Icon.svelte";
  import { onMount } from "svelte";
  import { fade, slide } from "svelte/transition";
  import { api, errText } from "../api";
  import { app } from "../app.svelte";
  import { sizeText } from "../media";
  import { d } from "../motion.svelte";
  import type { LiveFolder, VaultItem } from "../types";
  import { entries, here, plain, vault, versions, type VaultEntry } from "../vault.svelte";
  import LiveCard from "./LiveCard.svelte";
  import LiveShare from "./LiveShare.svelte";
  import Modal from "./Modal.svelte";
  import VaultAdd from "./VaultAdd.svelte";
  import VaultFile from "./VaultFile.svelte";

  let query = $state("");
  let error = $state<string | null>(null);
  let adding = $state<string[] | null>(null);
  let removing = $state<{ title: string; items: VaultItem[]; versions?: boolean } | null>(null);
  let linking = $state<string | null>(null);
  let stopping = $state<LiveFolder | null>(null);
  let dropping = $state(false);
  let open = $state<Record<string, boolean>>({});

  const who = $derived(app.vault?.contact ?? null);
  const items = $derived(who ? vault.items.filter((i) => i.contact === who) : vault.items);
  const files = $derived(versions(items));
  const words = $derived(plain(query).split(/\s+/).filter(Boolean));
  const found = $derived(
    files.filter((f) => {
      const text = [f.newest, ...f.older].map((i) => plain(`${i.folder}/${i.name} ${i.note}`)).join("\n");
      return words.every((w) => text.includes(w));
    }),
  );
  const live = $derived(vault.live.filter((l) => !who || l.contact === who));
  /** One card per folder: one of mine can be shared with several people. */
  const cards = $derived.by(() => {
    const out = new Map<string, LiveFolder[]>();
    for (const l of live) {
      const key = l.mine ? `mine\n${l.root}` : l.id;
      out.set(key, [...(out.get(key) ?? []), l]);
    }
    return [...out].map(([key, rows]) => ({ key, rows }));
  });
  const linked = $derived(new Set(live.map((l) => l.id)));
  const list = $derived(entries(found.filter((f) => !f.newest.live || !linked.has(f.newest.live))));
  const total = $derived(vault.items.filter(here).reduce((n, i) => n + i.size, 0));
  const nameOf = (key: string) => app.contact(key)?.name ?? "them";

  onMount(() => {
    vault.opened();
    let gone = false;
    let unlisten: (() => void) | undefined;
    import("@tauri-apps/api/webview")
      .then(({ getCurrentWebview }) =>
        getCurrentWebview().onDragDropEvent((e) => {
          const p = e.payload;
          // Something else is open on top, or there's nobody to add files for.
          const free = !app.modal && !removing && !linking && !stopping && app.contacts.length > 0;
          dropping = free && (p.type === "enter" || (p.type === "over" && dropping));
          if (p.type === "drop" && free && p.paths.length) add(p.paths);
        }),
      )
      .then((un) => (gone ? un() : (unlisten = un)))
      .catch(() => {});
    return () => {
      gone = true;
      unlisten?.();
      vault.closed();
    };
  });

  function add(paths: string[]) {
    error = null;
    adding = [...new Set([...(adding ?? []), ...paths])];
  }

  function added(paths: string[]) {
    const left = (adding ?? []).filter((p) => !paths.includes(p));
    adding = left.length ? left : null;
  }

  async function pick(directory: boolean) {
    error = null;
    try {
      const dialog = await import("@tauri-apps/plugin-dialog");
      const picked = await dialog.open({ multiple: true, directory, title: directory ? "Add folders" : "Add files" });
      if (picked) add(Array.isArray(picked) ? picked : [picked]);
    } catch (e) {
      error = errText(e);
    }
  }

  async function pickFolder(title: string): Promise<string | null> {
    const dialog = await import("@tauri-apps/plugin-dialog");
    const p = await dialog.open({ directory: true, title });
    return Array.isArray(p) ? (p[0] ?? null) : p;
  }

  const link = () => act(async () => (linking = await pickFolder("Pick a folder to share live")));
  const keep = (l: LiveFolder) =>
    act(async () => {
      const parent = await pickFolder(`Where to keep ${l.name}`);
      if (parent) await api.liveKeep(l.id, parent);
    });

  function stop() {
    const l = stopping!;
    stopping = null;
    act(() => api.liveStop(l.id));
  }

  async function act(fn: () => Promise<unknown>) {
    error = null;
    try {
      await fn();
    } catch (e) {
      error = errText(e);
    }
  }

  const save = (i: VaultItem, pick: boolean) => act(() => api.vaultSave([i.id], null, pick));
  const download = (i: VaultItem) => act(() => api.vaultDownload(i.id));
  const all = (e: VaultEntry) => e.files.flatMap((f) => [f.newest, ...f.older]);
  /** Of each file, the newest version that's here. */
  const saveable = (e: VaultEntry) => e.files.flatMap((f) => [f.newest, ...f.older].find(here) ?? []);
  const saveFolder = (e: VaultEntry, pick: boolean) =>
    act(async () => {
      const got = saveable(e);
      const [of, missing] = [e.files.length, e.files.length - got.length];
      const old = got.filter((i) => !e.files.some((f) => f.newest === i)).length;
      if (!(await api.vaultSave(got.map((i) => i.id), e.name, pick)) || (!missing && !old)) return;
      const isnt = `${missing} ${missing === 1 ? "isn't" : "aren't"} here yet`;
      const older = `${old} ${old === 1 ? "is an older version" : "are older versions"}`;
      app.showToast(`Saved ${got.length} of ${of} files. ${missing && old ? `${isnt}, and ${older}` : missing ? isnt : older}.`);
    });
  const ask = (items: VaultItem[], old: boolean) =>
    (removing = { title: old ? `this version of ${items[0].name}` : items[0].name, items, versions: items.length > 1 });

  function remove() {
    const ids = removing!.items.map((i) => i.id);
    removing = null;
    act(() => api.vaultRemove(ids));
  }

  function folderState(e: VaultEntry): string {
    const left = e.files.filter((f) => (f.newest.mine ? !f.newest.delivered : f.newest.state !== "done")).length;
    if (e.newest.mine) return left ? `${e.files.length - left} of ${e.files.length} delivered` : "✓ Delivered";
    return left ? `${e.files.length - left} of ${e.files.length} here` : "";
  }
</script>

{#if adding}
  <VaultAdd paths={adding} contact={who} onclose={() => (adding = null)} onadded={added} />
{/if}
{#if linking}
  <LiveShare path={linking} contact={who} onclose={() => (linking = null)} />
{/if}
{#if stopping}
  {@const l = stopping}
  {@const name = nameOf(l.contact)}
  <Modal title={l.mine ? `Stop sharing ${l.name} with ${name}?` : `Stop keeping ${l.name} here?`} onclose={() => (stopping = null)} width={420}>
    <p class="hint">
      Nothing is deleted.
      {#if l.mine}Your folder stays as it is, and {name} keeps what's already on their computer. What you change from now on stays with you.
      {:else}The folder on this computer stays as it is, but no longer changes along with {name}'s. You can still get the files here in the vault.{/if}
    </p>
    <div class="actions">
      <button class="btn ghost" onclick={() => (stopping = null)}>Cancel</button>
      <button class="btn danger" onclick={stop}>{l.mine ? "Stop sharing" : "Stop"}</button>
    </div>
  </Modal>
{/if}
{#if removing}
  {@const r = removing}
  {@const mine = r.items[0].mine}
  {@const many = r.items.length > 1}
  <Modal title="Remove {r.title}?" onclose={() => (removing = null)} width={420}>
    <p class="hint">
      {#if mine}
        {r.versions ? (r.items.length === 2 ? "Its two versions are" : `All ${r.items.length} versions are`) : many ? "Everything in it is" : "It's"} taken out of the vault here, and no longer sent. {nameOf(r.items[0].contact)} keeps any copy that already arrived. The original on your disk isn't touched.
      {:else}
        This removes only {many ? "your copies" : "your copy"} from the vault{r.versions ? (r.items.length === 2 ? ", both versions" : `, all ${r.items.length} versions`) : ""}. {nameOf(r.items[0].contact)}'s stays. This can't be undone.
      {/if}
    </p>
    <div class="actions">
      <button class="btn ghost" onclick={() => (removing = null)}>Cancel</button>
      <button class="btn danger" onclick={remove}>Remove</button>
    </div>
  </Modal>
{/if}

<section class="vault" aria-labelledby="vault-title">
  <header class="head">
    <div class="who">
      <h1 id="vault-title">Vault</h1>
      <div class="sub"><span class="lock"><Icon name="lock" size={12} /></span> encrypted, only on your computers{total ? ` · ${sizeText(total)} here` : ""}</div>
    </div>
    <input type="search" aria-label="Search the vault" placeholder="Search" bind:value={query} spellcheck="false" />
    <button class="btn" onclick={link} disabled={!app.contacts.length} title="A folder of yours that stays up to date on their side"><Icon name="link" size={16} /> Link a folder</button>
    <button class="btn" onclick={() => pick(true)} disabled={!app.contacts.length}>Add folder</button>
    <button class="btn primary" onclick={() => pick(false)} disabled={!app.contacts.length}>Add files</button>
  </header>
  {#if app.contacts.length > 1}
    <div class="people" role="group" aria-label="Show files with">
      <button class="chip" class:on={!who} aria-pressed={!who} onclick={() => (app.vault = { contact: null })}>Everyone</button>
      {#each app.contacts as c (c.key)}
        <button class="chip" class:on={who === c.key} aria-pressed={who === c.key} onclick={() => (app.vault = { contact: c.key })}>{c.name}</button>
      {/each}
    </div>
  {/if}
  {#if app.toast}<div class="banner" role="status" transition:slide={{ duration: d(200) }}>✓ {app.toast}</div>{/if}
  {#if error}<div class="banner bad" role="alert">{error}</div>{/if}

  <div class="body">
    {#if !files.length && !live.length}
      <div class="empty">
        <div class="big"><Icon name="vault" size={44} /></div>
        {#if app.contacts.length}
          <h2>Drop files or folders here</h2>
          <p>They go straight to {who ? `${nameOf(who)}'s` : "the other person's"} computer, encrypted. No links, no uploads to anyone's cloud.</p>
          <p>Or <button class="inline" onclick={link}>link a folder</button>: whatever you put in it is there for them by itself.</p>
          <p class="hint">Files travel while both computers are on with YaKluu open, up to 2 GB each. Once one arrives, both of you have it.</p>
        {:else}
          <h2>Add a contact first</h2>
          <p>Then drop files here and they land on their computer.</p>
        {/if}
      </div>
    {:else if words.length && !found.length}
      <p class="none">Nothing matches “{query.trim()}”.</p>
    {:else}
      <ul class="rows">
        {#if !words.length}
          {#each cards as c (c.key)}
            <LiveCard rows={c.rows} {files} onopen={(l) => act(() => api.liveOpen(l.id))} onedit={(l, on) => act(() => api.liveEdit(l.id, on))}
              onkeep={keep} onstop={(l) => (l.ended ? act(() => api.liveStop(l.id)) : (stopping = l))}
              onrelease={(l) => act(() => api.liveRelease(l.id))} onget={(ids) => act(() => Promise.all(ids.map(api.vaultDownload)))} onsave={save} ondownload={download} onremove={ask} />
          {/each}
        {/if}
        {#each words.length ? found.map((f) => ({ key: f.key, name: f.newest.name, folder: false, files: [f], newest: f.newest })) : list as e (e.key)}
          {#if e.folder}
            {@const ready = saveable(e)}
            <li class="entry" aria-label={e.name}>
              <div class="line">
                <button class="folder" aria-expanded={!!open[e.key]} onclick={() => (open[e.key] = !open[e.key])}>
                  <span class="icon" aria-hidden="true"><Icon name={open[e.key] ? "opened" : "folder"} size={20} /></span>
                  <span class="t">
                    <span class="name">{e.name}{#if all(e).some((i) => vault.fresh.has(i.id))}<b class="new">New</b>{/if}</span>
                    <span class="meta">
                      {[e.files.length === 1 ? "1 file" : `${e.files.length} files`, sizeText(e.files.reduce((n, f) => n + f.newest.size, 0)),
                        e.newest.mine ? `You → ${nameOf(e.newest.contact)}` : `From ${nameOf(e.newest.contact)}`, folderState(e)].filter(Boolean).join(" · ")}
                    </span>
                  </span>
                </button>
                {#if ready.length}
                  <button class="act" aria-label="Save folder to Downloads" title="Save folder to Downloads" onclick={() => saveFolder(e, false)}><Icon name="download" /></button>
                  <button class="act" aria-label="Save folder somewhere else" title="Save folder somewhere else…" onclick={() => saveFolder(e, true)}><Icon name="folder" /></button>
                {/if}
                <button class="act" aria-label="Remove folder" title="Remove folder" onclick={() => (removing = { title: e.name, items: all(e) })}><Icon name="trash" /></button>
              </div>
              {#if open[e.key]}
                <ul class="inside" aria-label="Files in {e.name}" transition:slide={{ duration: d(180) }}>
                  {#each e.files as f (f.key)}
                    <VaultFile file={f} inside={e.name} onsave={save} ondownload={download} onremove={ask} />
                  {/each}
                </ul>
              {/if}
            </li>
          {:else}
            <VaultFile file={e.files[0]} onsave={save} ondownload={download} onremove={ask} />
          {/if}
        {/each}
      </ul>
    {/if}
  </div>
  {#if dropping}<div class="over" transition:fade={{ duration: d(120) }}>Drop to add to the vault</div>{/if}
</section>

<style>
  .vault { flex: 1; display: flex; flex-direction: column; min-width: 0; position: relative; }
  .head { display: flex; align-items: center; gap: 10px; padding: 12px 18px; border-bottom: 1px solid var(--line); flex: none; }
  .who { flex: 1; min-width: 0; }
  h1 { margin: 0; font-size: 16px; }
  .sub { color: var(--muted); font-size: 12px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .head .btn { white-space: nowrap; flex: none; }
  /* A small window: the name and the search on one line, the buttons on the next. */
  @media (max-width: 900px) {
    .head { flex-wrap: wrap; }
    .who { flex: 1 0 45%; }
    .head input { flex: 1 0 40%; min-width: 0; }
  }
  input[type="search"] { background: var(--panel2); border: 1px solid var(--line); border-radius: 8px; padding: 8px 10px; width: 200px; min-width: 80px; }
  input[type="search"]:focus { border-color: var(--accent); outline: none; }
  .people { display: flex; flex-wrap: wrap; gap: 6px; padding: 10px 18px 0; flex: none; }
  .chip { background: var(--panel2); border: 1px solid var(--line); border-radius: 999px; padding: 4px 13px; font-size: 13px; color: var(--muted); transition: background-color 120ms ease, color 120ms ease; }
  .chip:hover { color: var(--text); }
  .chip.on { background: var(--accent2); border-color: var(--accent2); color: #fff; font-weight: 600; }
  .banner { padding: 8px 18px; font-size: 13px; background: rgba(63, 207, 142, 0.1); color: #7fe2b3; margin-top: 10px; flex: none; }
  .banner.bad { background: rgba(239, 100, 97, 0.12); color: #f5a3a1; }
  .body { flex: 1; overflow-y: auto; min-height: 0; padding: 12px 18px 18px; display: flex; flex-direction: column; }
  .rows, .inside { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; }
  .rows { gap: 8px; }
  /* Rows off screen aren't laid out or drawn, so a thousand files scroll like ten. */
  .rows > :global(.entry) { background: var(--panel); border: 1px solid var(--line); border-radius: 12px; padding: 10px 12px; flex: none;
    content-visibility: auto; contain-intrinsic-size: auto 60px; transition: border-color 120ms ease; }
  .rows > :global(.entry:hover) { border-color: #3a4150; }
  .inside { margin: 8px 0 0 18px; padding-left: 14px; border-left: 2px solid var(--line); gap: 10px; }
  .line { display: flex; align-items: center; gap: 2px; }
  .folder { flex: 1; min-width: 0; display: flex; align-items: center; gap: 12px; background: none; border: 0; padding: 0; text-align: left; border-radius: 9px; }
  .icon { font-size: 20px; width: 38px; height: 38px; display: grid; place-items: center; background: var(--panel2); border-radius: 9px; flex: none; }
  .t { flex: 1; min-width: 0; display: block; }
  .name { font-weight: 600; display: flex; align-items: center; gap: 8px; overflow-wrap: anywhere; }
  .meta { color: var(--muted); font-size: 12px; display: block; }
  .new { font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.5px; color: #fff; background: var(--accent2); border-radius: 999px; padding: 1px 7px; flex: none; }
  .act { background: none; border: 0; border-radius: 8px; width: 32px; height: 32px; font-size: 15px; opacity: 0.75; flex: none; transition: background-color 120ms ease, opacity 120ms ease; }
  .act:hover, .act:focus-visible { background: var(--panel2); opacity: 1; }
  .empty { margin: auto; text-align: center; max-width: 420px; border: 2px dashed var(--line); border-radius: 18px; padding: 34px 30px; }
  .big { display: grid; place-items: center; color: var(--accent); font-size: 40px; }
  h2 { margin: 8px 0 6px; font-size: 18px; }
  .empty p { margin: 0 0 10px; }
  .inline { background: none; border: 0; padding: 0; color: var(--accent); font: inherit; text-decoration: underline; }
  .lock { display: inline-block; vertical-align: -1.5px; }
  .hint { color: var(--muted); font-size: 13px; margin: 6px 0 14px; }
  .none { color: var(--muted); text-align: center; margin: auto; }
  .actions { display: flex; justify-content: flex-end; gap: 10px; }
  .danger { background: var(--bad); color: #fff; border-color: transparent; }
  .danger:hover { filter: brightness(1.1); background: var(--bad); }
  .over { position: absolute; inset: 10px; z-index: 5; display: grid; place-items: center; border: 2px dashed var(--accent); border-radius: 16px;
    background: rgba(20, 22, 27, 0.88); font-size: 18px; font-weight: 600; pointer-events: none; }
</style>
