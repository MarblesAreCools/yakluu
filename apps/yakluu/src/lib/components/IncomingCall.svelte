<script lang="ts">
  // Someone is calling. Only Accept or Decline closes this: Esc and clicks outside do nothing.
  import { onMount } from "svelte";
  import { fade, scale } from "svelte/transition";
  import { api } from "../api";
  import { d } from "../motion.svelte";
  import type { ContactView } from "../types";
  import Avatar from "./Avatar.svelte";

  let { contact }: { contact: ContactView } = $props();
  let box: HTMLDivElement | undefined = $state();
  let busy = $state(false);

  onMount(() => box?.focus());

  async function act(f: () => Promise<null>) {
    busy = true;
    try {
      await f();
    } catch {
      // The core ends or keeps the call; the popup follows its state.
    }
    busy = false;
  }

  function keydown(e: KeyboardEvent) {
    // Nothing behind the popup reacts to keys while it's up, and Esc doesn't decline.
    if (e.key === "Escape") e.preventDefault();
    e.stopPropagation();
  }
</script>

<div class="scrim" transition:fade={{ duration: d(160) }} role="presentation">
  <div class="pop" bind:this={box} role="dialog" aria-modal="true" aria-label="Incoming call" tabindex="-1"
    onkeydown={keydown} transition:scale={{ start: 0.96, duration: d(180) }}>
    <div class="pulse"><Avatar name={contact.name} src={contact.avatar_b64} size={84} /></div>
    <div class="name">{contact.name}</div>
    <div class="what">Incoming call</div>
    <div class="row">
      <button class="btn no" disabled={busy} onclick={() => act(api.callDecline)}>Decline</button>
      <button class="btn go" disabled={busy} onclick={() => act(api.callAccept)}>Accept</button>
    </div>
  </div>
</div>

<style>
  .scrim { position: fixed; inset: 0; background: rgba(5, 6, 9, 0.62); display: grid; place-items: center; z-index: 60; padding: 16px;
    backdrop-filter: blur(2px); }
  .pop { width: 300px; max-width: 100%; background: var(--panel); border: 1px solid var(--line); border-radius: 16px; padding: 26px 22px 20px;
    display: flex; flex-direction: column; align-items: center; gap: 6px; box-shadow: 0 20px 60px rgba(0, 0, 0, 0.45); outline: none; }
  .pulse { border-radius: 50%; animation: pulse 1.6s ease-out infinite; margin-bottom: 6px; }
  @keyframes pulse { 0% { box-shadow: 0 0 0 0 rgba(63, 207, 142, 0.5); } 100% { box-shadow: 0 0 0 18px rgba(63, 207, 142, 0); } }
  .name { font-weight: 700; font-size: 18px; max-width: 100%; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .what { color: var(--muted); font-size: 13px; }
  .row { display: flex; gap: 12px; margin-top: 14px; width: 100%; }
  .row .btn { flex: 1; }
  .btn.no { background: var(--bad); border-color: var(--bad); color: #fff; font-weight: 700; }
</style>
