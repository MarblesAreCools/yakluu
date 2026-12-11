<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { api } from "../api";

  type Step = "idle" | "checking" | "latest" | "ready" | "installing" | "checkFailed" | "installFailed";
  let step = $state<Step>("idle");
  let version = $state("");
  let next = $state("");
  let pct = $state(0);
  let unlisten: (() => void) | null = null;
  let gone = false;

  onMount(async () => {
    version = await api.appVersion().catch(() => "");
    const off = await api.onUpdateProgress(({ done, total }) => {
      pct = total ? Math.min(100, Math.floor((done * 100) / total)) : 0;
    });
    if (gone) off();
    else unlisten = off;
  });
  onDestroy(() => {
    gone = true;
    unlisten?.();
  });

  async function check() {
    if (step === "checking" || step === "installing") return;
    step = "checking";
    try {
      const v = await api.checkUpdate();
      if (v) {
        next = v;
        step = "ready";
      } else step = "latest";
    } catch {
      step = "checkFailed";
    }
  }

  async function install() {
    if (step === "installing") return;
    step = "installing";
    pct = 0;
    try {
      await api.installUpdate(); // The app restarts when it's done.
    } catch {
      step = "installFailed";
    }
  }
</script>

<div class="section" role="group" aria-label="Updates">
  <div class="label">Updates</div>
  <div class="row">
    <span class="ver">YaKluu {version}</span>
    {#if step === "ready" || step === "installing" || step === "installFailed"}
      <button type="button" class="btn primary" disabled={step === "installing"} onclick={install}>Update and restart</button>
    {:else}
      <button type="button" class="btn" disabled={step === "checking"} onclick={check}>
        {step === "checking" ? "Checking…" : "Check for updates"}
      </button>
    {/if}
  </div>
  {#if step === "latest"}
    <p class="hint">You have the latest version.</p>
  {:else if step === "ready"}
    <p class="hint">Version {next} is ready.</p>
  {:else if step === "installing"}
    <div class="progress">
      <div class="bar" role="progressbar" aria-label="Downloading update" aria-valuemin="0" aria-valuemax="100"
        aria-valuenow={pct}><span style:width="{pct}%"></span></div>
      <span class="pct">Downloading… {pct}%</span>
    </div>
  {:else if step === "checkFailed"}
    <p class="error">Couldn't check for updates. Check your internet and try again.</p>
  {:else if step === "installFailed"}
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
