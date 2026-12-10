<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { slide } from "svelte/transition";
  import { api, errText } from "../api";
  import { app } from "../app.svelte";
  import { d } from "../motion.svelte";
  import type { DeviceView, PairOffer } from "../types";

  let offer = $state<PairOffer | null>(null);
  let now = $state(Date.now());
  let error = $state<string | null>(null);
  let confirming = $state<string | null>(null);
  let keepAwake = $state<boolean | null>(null);
  let copied = $state(false);
  let justPaired = $state<string | null>(null);
  let known = new Set<string>();
  const timer = setInterval(() => (now = Date.now()), 1000);

  const left = $derived(offer ? Math.max(0, offer.expires_at - now) : 0);
  const expired = $derived(offer !== null && left === 0);
  const countdown = $derived(`${Math.floor(left / 60_000)}:${String(Math.floor((left % 60_000) / 1000)).padStart(2, "0")}`);

  onMount(async () => {
    await app.loadDevices();
    known = new Set((app.devices ?? []).map((x) => x.key));
    keepAwake = await api.getKeepAwake().catch(() => null);
  });

  // A phone that just paired closes the code.
  $effect(() => {
    const list = app.devices ?? [];
    const added = list.find((x) => !known.has(x.key));
    known = new Set(list.map((x) => x.key));
    if (added && offer) {
      offer = null;
      justPaired = added.name;
    }
  });

  onDestroy(() => {
    clearInterval(timer);
    if (offer) api.pairCancel().catch(() => {});
  });

  async function start() {
    error = null;
    justPaired = null;
    try {
      offer = await api.pairStart();
      now = Date.now();
    } catch (e) {
      error = errText(e);
    }
  }

  function stop() {
    offer = null;
    api.pairCancel().catch(() => {});
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(offer?.code ?? "");
      copied = true;
      setTimeout(() => (copied = false), 2000);
    } catch {
      error = "Couldn't copy. Select the code and copy it yourself.";
    }
  }

  async function remove(dev: DeviceView) {
    confirming = null;
    error = null;
    try {
      await api.removeDevice(dev.key);
      await app.loadDevices();
    } catch (e) {
      error = errText(e);
    }
  }

  async function toggleAwake() {
    if (keepAwake === null) return;
    try {
      keepAwake = await api.setKeepAwake(!keepAwake);
    } catch (e) {
      error = errText(e);
    }
  }

  const added = (ms: number) => new Date(ms).toLocaleDateString([], { month: "short", day: "numeric", year: "numeric" });
</script>

<div class="section phones">
  <div class="label">Phones</div>
  <p class="hint">Use YaKluu on your phone. It reaches your messages through this computer, so keep YaKluu running here.</p>

  {#if app.devices?.length}
    <ul class="list">
      {#each app.devices as dev (dev.key)}
        <li transition:slide={{ duration: d(160) }}>
          <span class="dot" class:on={dev.online} aria-hidden="true"></span>
          <div class="t">
            <div class="n">{dev.name}</div>
            <div class="sub">{dev.online ? "Connected now" : `Paired ${added(dev.added_at)}`}</div>
          </div>
          {#if confirming === dev.key}
            <span class="ask">Remove {dev.name}? It's disconnected right away.</span>
            <button type="button" class="btn ghost" onclick={() => (confirming = null)}>Cancel</button>
            <button type="button" class="btn danger" onclick={() => remove(dev)}>Remove</button>
          {:else}
            <button type="button" class="btn ghost" aria-label="Remove {dev.name}" onclick={() => (confirming = dev.key)}>Remove</button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  {#if justPaired}<p class="ok" role="status">{justPaired} is paired.</p>{/if}

  {#if offer}
    <div class="offer" transition:slide={{ duration: d(180) }} role="group" aria-label="Pairing code">
      {#if expired}
        <p>This code expired.</p>
        <div class="row">
          <button type="button" class="btn primary" onclick={start}>Make a new code</button>
          <button type="button" class="btn ghost" onclick={stop}>Cancel</button>
        </div>
      {:else}
        <!-- The SVG comes from this computer's own QR generator. -->
        <div class="qr" aria-label="QR code for pairing">{@html offer.qr_svg}</div>
        <ol class="steps">
          <li>On your phone, open YaKluu from the Home Screen.</li>
          <li>Tap “Scan QR code” and point it here.</li>
          <li>Check your phone shows this computer's ID: <b class="id">{offer.computer_id}</b></li>
        </ol>
        <div class="row">
          <button type="button" class="btn" onclick={copy}>{copied ? "Copied!" : "Copy code instead"}</button>
          <button type="button" class="btn ghost" onclick={stop}>Cancel</button>
          <span class="exp">Expires in {countdown}</span>
        </div>
      {/if}
    </div>
  {:else}
    <div class="row"><button type="button" class="btn" onclick={start}>Pair a phone</button></div>
  {/if}

  {#if app.devices?.length && keepAwake !== null}
    <div class="switchrow">
      <span id="awake-label">Keep this computer awake while phones are paired</span>
      <button type="button" class="switch" role="switch" aria-checked={keepAwake} aria-labelledby="awake-label" onclick={toggleAwake}>
        <span class="knob"></span>
      </button>
    </div>
  {/if}
  {#if error}<div class="error" role="alert">{error}</div>{/if}
</div>

<style>
  .section { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid var(--line); padding-top: 14px; }
  .label { color: var(--muted); font-size: 12px; }
  .hint { color: var(--dim); font-size: 12px; margin: 0; }
  .list { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 6px; }
  .list li { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; background: var(--panel2); border-radius: 10px; padding: 8px 10px; }
  .dot { width: 8px; height: 8px; border-radius: 50%; background: var(--dim); flex: none; }
  .dot.on { background: var(--ok); }
  .t { flex: 1; min-width: 0; }
  .n { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sub { color: var(--muted); font-size: 12px; }
  .ask { width: 100%; order: 3; font-size: 12px; color: var(--muted); }
  .btn.danger { background: var(--bad); color: #fff; border-color: transparent; }
  .offer { background: var(--panel2); border-radius: 12px; padding: 14px; display: flex; flex-direction: column; gap: 10px; }
  .offer p { margin: 0; }
  .qr { width: 200px; height: 200px; align-self: center; border-radius: 10px; overflow: hidden; background: #fff; }
  .qr :global(svg) { width: 100%; height: 100%; display: block; }
  .steps { margin: 0; padding-left: 20px; color: var(--muted); font-size: 13px; display: flex; flex-direction: column; gap: 3px; }
  .id { color: var(--text); font-family: ui-monospace, monospace; letter-spacing: 1px; }
  .row { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .exp { color: var(--dim); font-size: 12px; margin-left: auto; font-variant-numeric: tabular-nums; }
  .ok { color: var(--ok); margin: 0; font-size: 13px; }
  .error { color: var(--bad); font-size: 13px; }
  .switchrow { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 4px; }
  .switch { width: 42px; height: 24px; border-radius: 12px; border: 0; padding: 0; background: #3a4150; position: relative; flex: none;
    transition: background-color 180ms ease; }
  .switch[aria-checked="true"] { background: var(--ok); }
  .knob { position: absolute; top: 3px; left: 3px; width: 18px; height: 18px; border-radius: 50%; background: #fff;
    transition: transform 180ms cubic-bezier(0.3, 0.7, 0.4, 1.2); }
  .switch[aria-checked="true"] .knob { transform: translateX(18px); }
</style>
