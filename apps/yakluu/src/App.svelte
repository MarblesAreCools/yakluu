<script lang="ts">
  import { onMount } from "svelte";
  import { fade, slide } from "svelte/transition";
  import { api } from "./lib/api";
  import { isWeb } from "./lib/transport";
  import { app } from "./lib/app.svelte";
  import { calls } from "./lib/calls.svelte";
  import { games } from "./lib/games/games.svelte";
  import { sizeText } from "./lib/media";
  import { d } from "./lib/motion.svelte";
  import AddContact from "./lib/components/AddContact.svelte";
  import Chat from "./lib/components/Chat.svelte";
  import NewGroup from "./lib/components/NewGroup.svelte";
  import HowItWorks from "./lib/components/HowItWorks.svelte";
  import IncomingCall from "./lib/components/IncomingCall.svelte";
  import Settings from "./lib/components/Settings.svelte";
  import Sidebar from "./lib/components/Sidebar.svelte";
  import StartupError from "./lib/components/StartupError.svelte";
  import Vault from "./lib/components/Vault.svelte";

  // Tell the app which chat is on screen, so only that chat's notifications are skipped.
  $effect(() => {
    // Only while the window is focused: an open chat in a background window isn't "read".
    const on = app.modal || app.vault || !app.focused ? null : app.selected;
    // Phone: the computer forgets this when the link drops, so say it again once back.
    if (app.remote && app.remote.state !== "online") return;
    api.setViewing(on).catch(() => {});
  });

  // The red count on the Dock / taskbar icon.
  $effect(() => {
    api.setBadge(app.unreadTotal).catch(() => {});
  });

  // No Reload/Inspect menu on right-click; text fields keep copy and paste.
  function noBrowserMenu(e: MouseEvent) {
    if (!(e.target as HTMLElement | null)?.closest("input, textarea, [contenteditable]")) e.preventDefault();
  }

  // Whose turn it is in each chat's latest games, for the list.
  $effect(() => {
    for (const c of app.chats) for (const m of (app.messages[c.key] ?? []).filter((m) => m.game).slice(-5)) games.load(m);
  });

  onMount(() => {
    app.init();
  });
</script>

<svelte:window onfocus={() => app.setFocused(true)} onblur={() => app.setFocused(false)} oncontextmenu={noBrowserMenu} />
<!-- A phone app in the background isn't reading anything. -->
<svelte:document onvisibilitychange={() => app.setFocused(document.visibilityState === "visible")} />

{#if !app.loaded}
  <div class="boot"></div>
{:else if app.startupError}
  <StartupError message={app.startupError} />
{:else}
  <div class="page" in:fade={{ duration: d(200) }}>
    {#if app.warning}
      <div class="warning" role="alert" transition:slide={{ duration: d(200) }}>⚠ {app.warning}</div>
    {/if}
    {#if app.disk.waiting.length && !isWeb}
      {@const n = app.disk.waiting.length}
      <div class="warning full" role="alert" transition:slide={{ duration: d(200) }}>
        <span><b>Your disk is almost full.</b> {n === 1 ? "1 file" : `${n} files`} ({sizeText(app.disk.bytes)}) {n === 1 ? "is" : "are"} waiting.
          {n === 1 ? "It comes by itself" : "They come by themselves"} once there's space.</span>
        <button class="btn small" onclick={() => api.diskRetry().catch(() => {})}>Try again</button>
      </div>
    {/if}
    <div class="shell" class:chatting={!!app.current}>
      <Sidebar />
      {#if app.vault}
        <div class="pane" in:fade={{ duration: d(160) }}><Vault /></div>
      {:else if app.current}
        {#key app.current.key}
          <div class="pane" in:fade={{ duration: d(160) }}><Chat contact={app.current.contact} group={app.current.group} /></div>
        {/key}
      {:else}
        <div class="welcome" in:fade={{ duration: d(200) }}>
          <div class="card">
            <div class="big">👋</div>
            {#if app.chats.length === 0 && isWeb}
              <h2>No chats yet</h2>
              <p>Add your partner in YaKluu on your computer; the chat shows up here too.</p>
            {:else if app.chats.length === 0}
              <h2>Add your partner to start chatting</h2>
              <p>Swap contact codes, compare safety numbers, and you're connected directly.</p>
              <button class="btn primary" onclick={() => (app.modal = "add")}>Add contact</button>
            {:else}
              <h2>Pick a chat</h2>
              <p>Choose one on the left.</p>
            {/if}
          </div>
        </div>
      {/if}
    </div>
  </div>
  {#if app.modal === "add"}<AddContact />
  {:else if app.modal === "group"}<NewGroup />
  {:else if app.modal === "settings"}<Settings />
  {:else if app.modal === "how"}<HowItWorks />{/if}
  {#if calls.call.phase === "incoming" && calls.call.peer && app.contact(calls.call.peer)}
    <IncomingCall contact={app.contact(calls.call.peer)!} />
  {/if}
{/if}

<style>
  .boot { height: 100%; background: var(--bg); }
  .page { display: flex; flex-direction: column; height: 100%; }
  .shell { display: flex; flex: 1; min-height: 0; }
  .pane { flex: 1; display: flex; min-width: 0; }
  /* Phones: one screen at a time, the chat list or a chat. */
  @media (max-width: 600px) {
    .shell.chatting > :global(.side), .shell:not(.chatting) > .welcome { display: none; }
    .pane { padding-bottom: env(safe-area-inset-bottom); padding-top: env(safe-area-inset-top); }
  }
  .welcome { flex: 1; display: grid; place-items: center; padding: 20px; }
  .card { text-align: center; max-width: 380px; }
  .big { font-size: 40px; animation: wave 1.8s ease-in-out 1; transform-origin: 70% 70%; }
  @keyframes wave { 0%, 60%, 100% { transform: rotate(0); } 15%, 45% { transform: rotate(14deg); } 30% { transform: rotate(-8deg); } }
  h2 { margin: 10px 0 6px; font-size: 18px; }
  p { color: var(--muted); margin: 0 0 16px; }
  .full { display: flex; align-items: center; gap: 12px; }
  .full span { flex: 1; }
  .warning { background: rgba(242, 184, 75, 0.12); color: #f6cf7f; border-bottom: 1px solid rgba(242, 184, 75, 0.3);
    padding: 8px 16px; font-size: 13px; flex: none; }
</style>
