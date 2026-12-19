<script lang="ts">
  import { onMount } from "svelte";
  import { api } from "../api";
  import { check, follow, install, PREPARING, upd } from "../updates.svelte";

  let version = $state("");
  onMount(async () => {
    version = await api.appVersion().catch(() => "");
    await follow();
  });
</script>

<div class="section" role="group" aria-label="Updates">
  <div class="label">Updates</div>
  <div class="row">
    <span class="ver">YaKluu {version}</span>
    {#if upd.step === "ready" || upd.step === "installing" || upd.step === "installFailed"}
      <button type="button" class="btn primary" disabled={upd.step === "installing"} onclick={install}>Update and restart</button>
    {:else}
      <button type="button" class="btn" disabled={upd.step === "checking"} onclick={check}>
        {upd.step === "checking" ? "Checking…" : "Check for updates"}
      </button>
    {/if}
  </div>
  {#if upd.step === "latest"}
    <p class="hint">You have the latest version.</p>
  {:else if upd.step === "ready"}
    <p class="hint">Version {upd.next} is ready.</p>
  {:else if upd.step === "installing"}
    <div class="progress">
      <div class="bar" role="progressbar" aria-label="Downloading update" aria-valuemin="0" aria-valuemax="100"
        aria-valuenow={upd.pct}><span style:width="{upd.pct}%"></span></div>
      <span class="pct">Downloading… {upd.pct}%</span>
    </div>
  {:else if upd.step === "preparing"}
    <p class="hint">{PREPARING}</p>
  {:else if upd.step === "checkFailed"}
    <p class="error">Couldn't check for updates. Check your internet and try again.</p>
  {:else if upd.step === "installFailed"}
    <p class="error">The update couldn't be installed. Try again later.</p>
  {/if}
</div>

<style>
  .section { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid var(--line); padding-top: 14px; }
  .label { color: var(--muted); font-size: 12px; }
  .row { display: flex; align-items: center; gap: 10px; justify-content: space-between; }
  .ver { font-weight: 600; }
  .hint { color: var(--dim); font-size: 12px; margin: 0; }
  .error { color: var(--bad); font-size: 12px; margin: 0; }
  .progress { display: flex; align-items: center; gap: 10px; }
  .bar { flex: 1; height: 6px; border-radius: 3px; background: var(--panel2); overflow: hidden; }
  .bar span { display: block; height: 100%; background: var(--accent); transition: width 0.2s; }
  .pct { color: var(--muted); font-size: 12px; white-space: nowrap; }
</style>
