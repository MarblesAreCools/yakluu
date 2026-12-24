<script lang="ts">
  import Icon from "./Icon.svelte";
  // The call with this chat's contact: who, how long, and the buttons.
  import { onDestroy } from "svelte";
  import { slide } from "svelte/transition";
  import { api } from "../api";
  import { calls, PTT_PROBLEM } from "../calls.svelte";
  import { d } from "../motion.svelte";
  import type { CallView, ContactView } from "../types";
  import Avatar from "./Avatar.svelte";
  import Badge from "./Badge.svelte";

  let { contact, call, ended }: { contact: ContactView; call: CallView | null; ended: string | null } = $props();

  let now = $state(Date.now());
  const tick = setInterval(() => (now = Date.now()), 1000);
  onDestroy(() => clearInterval(tick));

  function clock(ms: number): string {
    const s = Math.max(0, Math.floor(ms / 1000));
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const ss = String(s % 60).padStart(2, "0");
    return h ? `${h}:${String(m).padStart(2, "0")}:${ss}` : `${m}:${ss}`;
  }

  const on = (f: () => Promise<null>) => f().catch(() => {});
</script>

<div class="bar" role="region" aria-label="Call" transition:slide={{ duration: d(160) }}>
  <div class="av" class:talking={!!call?.peer_talking}>
    <Avatar name={contact.name} src={contact.avatar_b64} size={32} />
  </div>
  <div class="who">
    <div class="n">
      {contact.name}
      {#if call?.peer_muted}<span class="peer" role="img" aria-label="{contact.name} is muted" title="{contact.name} is muted"><Icon name="micoff" size={13} /></span>{/if}
      {#if call?.peer_deafened}<span class="peer" role="img" aria-label="{contact.name} is deafened" title="{contact.name} is deafened"><Icon name="soundoff" size={13} /></span>{/if}
    </div>
    <div class="sub">
      {#if !call}
        <span class="ended">{ended}</span>
      {:else if call.phase === "outgoing"}
        Calling {contact.name}…
      {:else if call.phase === "reconnecting"}
        <span class="warn">Reconnecting…</span>
      {:else if call.started_at}
        <span role="timer">{clock(now - call.started_at)}</span>
        {#if call.path === "direct" || call.path === "relay"}<Badge state={call.path} />{/if}
      {/if}
    </div>
    {#if call && calls.micError}<div class="problem" role="status">{calls.micError}</div>{/if}
    {#if call && calls.pttProblem}<div class="problem" role="status">{PTT_PROBLEM}</div>{/if}
    {#if call && calls.videoError}<div class="problem" role="status">{calls.videoError}</div>{/if}
  </div>
  {#if call?.phase === "outgoing"}
    <button class="btn no" onclick={() => on(api.callLeave)}>Cancel</button>
  {:else if call}
    <button class="tool" class:on={call.muted} aria-label={call.muted ? "Unmute" : "Mute"} title={call.muted ? "Unmute" : "Mute"}
      aria-pressed={call.muted} onclick={() => on(() => api.callMute(!call.muted))}><Icon name={call.muted ? "micoff" : "mic"} /></button>
    <button class="tool" class:on={call.deafened} aria-label={call.deafened ? "Undeafen" : "Deafen"} title={call.deafened ? "Undeafen" : "Deafen"}
      aria-pressed={call.deafened} onclick={() => on(() => api.callDeafen(!call.deafened))}><Icon name={call.deafened ? "soundoff" : "sound"} /></button>
    {#if call.phase === "active" || call.phase === "reconnecting"}
      <button class="tool" class:share={calls.video.screen} aria-label={calls.video.screen ? "Stop sharing" : "Share screen"}
        title={calls.video.screen ? "Stop sharing" : "Share screen"} aria-pressed={calls.video.screen}
        onclick={() => calls.toggle("screen")}><Icon name="screen" /></button>
      <button class="tool" class:share={calls.video.camera} aria-label={calls.video.camera ? "Camera off" : "Camera"}
        title={calls.video.camera ? "Camera off" : "Camera"} aria-pressed={calls.video.camera}
        onclick={() => calls.toggle("camera")}><Icon name="camera" /></button>
    {/if}
    <button class="btn no" onclick={() => on(api.callLeave)}>Leave</button>
  {/if}
</div>

<style>
  .bar { display: flex; align-items: center; gap: 12px; padding: 10px 18px; border-bottom: 1px solid var(--line);
    background: rgba(63, 207, 142, 0.07); flex: none; }
  .av { border-radius: 50%; box-shadow: 0 0 0 2px transparent; transition: box-shadow 120ms ease; flex: none; }
  .av.talking { box-shadow: 0 0 0 2px var(--ok); }
  .who { flex: 1; min-width: 0; }
  .n { font-weight: 700; font-size: 14px; display: flex; align-items: center; gap: 6px; }
  .peer { font-size: 12px; }
  .sub { color: var(--muted); font-size: 12px; display: flex; align-items: center; gap: 8px; min-height: 18px; }
  .sub [role="timer"] { font-variant-numeric: tabular-nums; color: var(--ok); }
  .warn { color: var(--warn); }
  .ended { color: var(--text); }
  .problem { color: var(--warn); font-size: 12px; margin-top: 3px; }
  .tool { background: var(--panel2); border: 1px solid var(--line); border-radius: 10px; width: 38px; height: 34px; display: grid; place-items: center; flex: none; }
  .tool:hover { background: var(--hover); }
  .tool.on { background: rgba(239, 100, 97, 0.18); border-color: var(--bad); color: #ffb3b1; }
  .tool.share { background: rgba(63, 207, 142, 0.18); border-color: var(--ok); color: var(--ok); }
  .btn.no { background: var(--bad); border-color: var(--bad); color: #fff; font-weight: 700; flex: none; }
</style>
