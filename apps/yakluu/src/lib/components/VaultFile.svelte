<script lang="ts">
  import Icon from "./Icon.svelte";
  import { slide } from "svelte/transition";
  import { app } from "../app.svelte";
  import { d } from "../motion.svelte";
  import { sizeText } from "../media";
  import type { VaultItem } from "../types";
  import { here, vault, type VaultFile } from "../vault.svelte";

  let { file, inside = "", onsave, onremove, ondownload }: {
    file: VaultFile;
    /** The top folder it's shown in. */
    inside?: string;
    onsave: (item: VaultItem, pick: boolean) => void;
    /** The file with all its versions, or just an old one. */
    onremove?: (items: VaultItem[], old: boolean) => void;
    ondownload: (item: VaultItem) => void;
  } = $props();

  const i = $derived(file.newest);
  const contact = $derived(app.contact(i.contact));
  const name = $derived(contact?.name ?? "them");
  const online = $derived(contact?.state === "direct" || contact?.state === "relay");
  const path = $derived(inside ? i.folder.slice(inside.length + 1) : i.folder);
  let open = $state(false);

  const ICONS: [RegExp, string][] = [
    [/\.(png|jpe?g|gif|webp|bmp|psd|svg|tga|tiff?)$/i, "🖼"], [/\.(mp4|mov|webm|mkv|avi)$/i, "🎬"],
    [/\.(mp3|wav|ogg|flac|m4a)$/i, "🎵"], [/\.(zip|rar|7z|gz|tar)$/i, "🗜"], [/\.rbx(l|m)x?$/i, "🧱"],
    [/\.(fbx|obj|blend|gltf|glb|stl)$/i, "🧊"], [/\.(luau?|js|ts|py|rs|json|html|css|toml|ya?ml)$/i, "📜"],
  ];
  const icon = $derived(ICONS.find(([re]) => re.test(i.name))?.[1] ?? "📄");

  function when(ts: number) {
    const t = new Date(ts);
    const today = t.toDateString() === new Date().toDateString();
    return today ? t.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" }) : t.toLocaleDateString([], { month: "short", day: "numeric" });
  }

  /** Where the file is, in words, and how that's going. */
  function status(i: VaultItem): { text: string; tone?: "ok" | "bad" | "go" } | null {
    // Nothing moves while they're away, whatever was last heard.
    const p = online ? vault.progress[i.id] : undefined;
    const pct = p ? Math.floor((p.done * 100) / Math.max(1, p.total)) : 0;
    const waiting = { text: `Waiting for ${name}'s computer` };
    if (i.mine) {
      if (i.delivered) return { text: "✓ Delivered", tone: "ok" };
      if (p) return { text: `Sending ${pct}%`, tone: "go" };
      if (online && app.disk.full.includes(i.contact)) return { text: `Waiting: ${name}'s disk is full`, tone: "bad" };
      return online ? { text: `Not on ${name}'s computer yet` } : waiting;
    }
    if (i.gone) return { text: `Removed by ${name}` };
    if (i.state === "failed") return { text: "Didn't arrive in one piece", tone: "bad" };
    if (p) return { text: `Receiving ${pct}%`, tone: "go" };
    if (app.disk.waiting.includes(i.id)) return { text: "Waiting for space on your disk", tone: "bad" };
    if (i.state === "fetching") return online ? { text: "On its way", tone: "go" } : waiting;
    return i.state === "waiting" ? { text: "Not downloaded" } : null;
  }
</script>

{#snippet actions(i: VaultItem)}
  {#if here(i)}
    <button class="act" aria-label="Save to Downloads" title="Save to Downloads" onclick={() => onsave(i, false)}><Icon name="download" /></button>
    <button class="act" aria-label="Save in another folder" title="Save in another folder…" onclick={() => onsave(i, true)}><Icon name="folder" /></button>
  {:else if i.state === "waiting"}
    <button class="btn small" onclick={() => ondownload(i)}>Download</button>
  {:else if i.state === "failed"}
    <button class="btn small" onclick={() => ondownload(i)}>Try again</button>
  {/if}
  {#if onremove}
    <button class="act" aria-label="Remove" title="Remove" onclick={() => (i === file.newest ? onremove([i, ...file.older], false) : onremove([i], true))}><Icon name="trash" /></button>
  {/if}
{/snippet}

{#snippet state(i: VaultItem)}
  {@const s = status(i)}
  {#if s}<span class="status {s.tone ?? ''}">{s.text}</span>{/if}
{/snippet}

<li class="entry file" class:nested={!!inside} aria-label={i.name}>
  <div class="line">
    <span class="icon" aria-hidden="true">{icon}</span>
    <div class="t">
      <div class="name"><span title={i.name}>{i.name}</span>{#if vault.fresh.has(i.id)}<b class="new">New</b>{/if}</div>
      <div class="meta">
        {#if path}<span>{path}</span>{/if}
        <span>{sizeText(i.size)}</span>
        {#if !inside}<span>{i.mine ? `You → ${name}` : `From ${name}`}</span>{/if}
        <span title={new Date(i.ts).toLocaleString()}>{when(i.ts)}</span>
        {@render state(i)}
      </div>
      {#if i.note}<div class="note">{i.note}</div>{/if}
      {#if file.older.length}
        <button class="olderbtn" aria-expanded={open} onclick={() => (open = !open)}>
          {file.older.length === 1 ? "1 older version" : `${file.older.length} older versions`}
        </button>
      {/if}
    </div>
    <div class="acts">{@render actions(i)}</div>
  </div>
  {#if open && file.older.length}
    <ul class="older" aria-label="Older versions of {i.name}" transition:slide={{ duration: d(160) }}>
      {#each file.older as o (o.id)}
        <li>
          <div class="meta">
            <span title={new Date(o.ts).toLocaleString()}>{when(o.ts)}</span>
            <span>{sizeText(o.size)}</span>
            {@render state(o)}
            {#if o.note}<span class="onote">{o.note}</span>{/if}
          </div>
          <div class="acts">{@render actions(o)}</div>
        </li>
      {/each}
    </ul>
  {/if}
</li>

<style>
  .file { list-style: none; }
  .line, .older li { display: flex; align-items: center; gap: 12px; }
  .icon { font-size: 20px; width: 38px; height: 38px; display: grid; place-items: center; background: var(--panel2); border-radius: 9px; flex: none; }
  .nested .icon { width: 30px; height: 30px; font-size: 15px; }
  .t { flex: 1; min-width: 0; }
  .name { font-weight: 600; display: flex; align-items: center; gap: 8px; min-width: 0; }
  .name span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .new { font-size: 10px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.5px; color: #fff; background: var(--accent2); border-radius: 999px; padding: 1px 7px; flex: none; }
  .meta { color: var(--muted); font-size: 12px; display: flex; flex-wrap: wrap; column-gap: 4px; min-width: 0; }
  .meta > :global(span:not(:first-child))::before { content: "· "; color: var(--dim); }
  .meta span { overflow-wrap: anywhere; }
  .status.ok { color: var(--ok); } .status.bad { color: var(--bad); } .status.go { color: var(--accent); }
  .note { font-size: 13px; margin-top: 3px; overflow-wrap: anywhere; }
  .olderbtn { background: none; border: 0; padding: 0; margin-top: 3px; color: var(--accent); font-size: 12px; }
  .olderbtn:hover { text-decoration: underline; }
  .acts { display: flex; align-items: center; gap: 2px; flex: none; }
  .act { background: none; border: 0; border-radius: 8px; width: 32px; height: 32px; display: grid; place-items: center; color: var(--muted); transition: background-color 120ms ease, color 120ms ease; }
  .act:hover, .act:focus-visible { background: var(--panel2); color: var(--text); }
  .small { padding: 5px 11px; font-size: 13px; }
  .older { list-style: none; margin: 8px 0 0 50px; padding: 2px 0 2px 12px; border-left: 2px solid var(--line); }
  .older .meta { flex: 1; }
</style>
