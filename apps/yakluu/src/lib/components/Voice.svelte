<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { api, errText } from "../api";
  import { beeps, canPickSpeaker, listDevices, micErrorText, openVoice, record, type VoiceIo } from "../voice/audio";
  import { loadVoice, saveVoice, voice } from "../voice/settings.svelte";

  const TEST_MS: number = (window as any).__VOICE_TEST_MS__ ?? 5000;

  let io = $state.raw<VoiceIo | null>(null);
  let testing = $state(false);
  let level = $state(0);
  let busy = $state<null | "recording" | "playing" | "echo">(null);
  let done = $state<null | "playback" | "echo">(null);
  let micMissing = $state(false);
  let speakerMissing = $state(false);
  let error = $state<{ text: string; settings: boolean } | null>(null);
  let saveError = $state<string | null>(null);
  let mics = $state<MediaDeviceInfo[]>([]);
  let speakers = $state<MediaDeviceInfo[]>([]);
  let destroyed = false;

  onMount(async () => {
    await loadVoice().catch((err) => (saveError = errText(err)));
    await refreshDevices();
  });

  onDestroy(() => {
    destroyed = true;
    stop();
  });

  async function refreshDevices() {
    try {
      ({ mics, speakers } = await listDevices());
    } catch {
      mics = [];
      speakers = [];
    }
  }

  /** Opens the mic (and speaker) if it isn't open yet. */
  async function ensureIo(): Promise<VoiceIo | null> {
    if (io) return io;
    error = null;
    try {
      const opened = await openVoice({ mic: voice.settings.mic, speaker: voice.settings.speaker });
      if (destroyed) {
        opened.close();
        return null;
      }
      io = opened;
      micMissing = opened.micMissing;
      speakerMissing = opened.speakerMissing;
      // Falls back slowly, as meters do, so short sounds stay visible.
      opened.onLevel((l) => (level = Math.max(l, level * 0.93)));
      await refreshDevices(); // Names show once the mic is allowed.
      return opened;
    } catch (err) {
      error = micErrorText(err, voice.os);
      return null;
    }
  }

  function stop() {
    io?.close();
    io = null;
    testing = false;
    level = 0;
  }

  async function toggleTest() {
    if (testing) return stop();
    if (await ensureIo()) testing = true;
  }

  async function playback() {
    done = null;
    const v = await ensureIo();
    if (!v) return;
    try {
      busy = "recording";
      const clip = await record(v, TEST_MS);
      busy = "playing";
      const heard = await api.voiceLoopback(clip);
      if (io === v) await v.play(heard);
      done = "playback";
    } catch (err) {
      error = { text: errText(err), settings: false };
    } finally {
      busy = null;
      if (!testing && io === v) stop();
    }
  }

  async function echoCheck() {
    done = null;
    const v = await ensureIo();
    if (!v) return;
    busy = "echo";
    const [clip] = await Promise.all([record(v, TEST_MS), v.play(beeps(TEST_MS))]);
    busy = "playing";
    if (io === v) await v.play(clip);
    busy = null;
    done = "echo";
    if (!testing && io === v) stop();
  }

  async function choose(kind: "mic" | "speaker", value: string) {
    saveError = null;
    try {
      await saveVoice({ [kind]: value || null });
    } catch (err) {
      saveError = errText(err);
      return;
    }
    // Reopen with the new device.
    if (io) {
      const wasTesting = testing;
      stop();
      if (wasTesting) await toggleTest();
    }
  }
</script>

<div class="section" role="group" aria-label="Voice">
  <div class="label">Voice</div>

  <label class="row">Microphone
    <select aria-label="Microphone" value={voice.settings.mic ?? ""} onchange={(e) => choose("mic", e.currentTarget.value)}>
      <option value="">Default</option>
      {#each mics as m (m.deviceId)}<option value={m.deviceId}>{m.label || "Microphone"}</option>{/each}
    </select>
  </label>
  {#if canPickSpeaker}
    <label class="row">Speaker
      <select aria-label="Speaker" value={voice.settings.speaker ?? ""} onchange={(e) => choose("speaker", e.currentTarget.value)}>
        <option value="">Default</option>
        {#each speakers as s (s.deviceId)}<option value={s.deviceId}>{s.label || "Speaker"}</option>{/each}
      </select>
    </label>
  {:else}
    <p class="hint">Uses your computer's default speaker.</p>
  {/if}
  {#if mics.length === 0 && !io}<p class="hint">Device names show after the mic test asks for the microphone.</p>{/if}

  <div class="row">
    <button type="button" class="btn" onclick={toggleTest} disabled={busy !== null}>
      {testing ? "Stop mic test" : "Start mic test"}
    </button>
    {#if testing}
      <div class="meter" role="meter" aria-label="Mic level" aria-valuemin="0" aria-valuemax="100"
        aria-valuenow={Math.round(level * 100)}><span style:width="{Math.round(level * 100)}%"></span></div>
    {/if}
  </div>
  <div class="row buttons">
    <button type="button" class="btn" onclick={playback} disabled={busy !== null}>Record and play back</button>
    <button type="button" class="btn" onclick={echoCheck} disabled={busy !== null}>Echo check</button>
  </div>
  <p class="hint">Use your speakers, not headphones.</p>

  {#if busy === "recording"}<p class="status">Recording… speak now</p>
  {:else if busy === "echo"}<p class="status">Playing beeps and listening…</p>
  {:else if busy === "playing"}<p class="status">Playing back how you'll sound…</p>
  {:else if done === "playback"}<p class="status">Done. That's how the other person will hear you.</p>
  {:else if done === "echo"}<p class="status">Done. If you heard the beeps in the playback, echo cancelling isn't working on this computer — tell the person who builds YaKluu.</p>
  {/if}

  {#if micMissing}<p class="hint">Your chosen microphone isn't connected, so the default one is used.</p>{/if}
  {#if speakerMissing}<p class="hint">Your chosen speaker isn't connected, so the default one is used.</p>{/if}
  {#if error}
    <div class="error" role="alert">{error.text}</div>
    {#if error.settings}
      <button type="button" class="btn" onclick={() => api.openPrivacy("microphone").catch(() => {})}>Open settings</button>
    {/if}
  {/if}
  {#if saveError}<div class="error" role="alert">{saveError}</div>{/if}
</div>

<style>
  .section { display: flex; flex-direction: column; gap: 8px; border-top: 1px solid var(--line); padding-top: 14px; }
  .label { color: var(--muted); font-size: 12px; }
  .row { display: flex; align-items: center; gap: 10px; justify-content: space-between; }
  .buttons { justify-content: flex-start; }
  select { max-width: 260px; }
  .meter { flex: 1; height: 8px; border-radius: 4px; background: var(--panel2); overflow: hidden; }
  .meter span { display: block; height: 100%; background: var(--ok); transition: width 60ms linear; }
  .hint { color: var(--dim); font-size: 12px; margin: 0; }
  .status { color: var(--muted); font-size: 12px; margin: 0; }
  .error { color: var(--bad); font-size: 12px; }
</style>
