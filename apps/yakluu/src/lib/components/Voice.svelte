<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import { api, errText } from "../api";
  import { beeps, canPickSpeaker, listDevices, MIC_GONE, micErrorText, openVoice, record, type VoiceIo } from "../voice/audio";
  import { keyFromEvent, keyLabel } from "../voice/keys";
  import { loadVoice, saveVoice, voice } from "../voice/settings.svelte";
  import type { ScreenQuality } from "../types";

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

  // Push-to-talk.
  let recordingKey = $state(false);
  let keyRefused = $state(false);
  let ptt = $state<null | "listening" | "needs_permission" | "unsupported">(null);
  let pttError = $state<string | null>(null);
  let held = $state(false);
  let listeningFor: string | null = null;
  let unlisten: (() => void) | null = null;

  onMount(async () => {
    const off = await api.onPttState((down) => (held = down));
    if (destroyed) off();
    else unlisten = off;
    await loadVoice().catch((err) => (saveError = errText(err)));
    await refreshDevices();
  });

  onDestroy(() => {
    destroyed = true;
    stop();
    stopRecordingKey();
    unlisten?.();
    if (listeningFor) void api.pttStop().catch(() => {});
  });

  // Listen for the key only while this section shows push-to-talk with a key.
  $effect(() => {
    const want = voice.loaded && voice.settings.mode === "ptt" ? voice.settings.ptt_key : null;
    if (want !== listeningFor) void listenFor(want);
  });

  async function listenFor(key: string | null) {
    listeningFor = key;
    held = false;
    pttError = null;
    if (!key) {
      ptt = null;
      await api.pttStop().catch(() => {});
      return;
    }
    try {
      const status = await api.pttStart(key);
      if (listeningFor === key && !destroyed) ptt = status;
    } catch (err) {
      if (listeningFor === key) pttError = errText(err);
    }
  }

  async function setMode(mode: "open" | "ptt") {
    saveError = null;
    try {
      await saveVoice({ mode });
    } catch (err) {
      saveError = errText(err);
    }
  }

  function onRecordKey(e: KeyboardEvent) {
    e.preventDefault();
    e.stopPropagation(); // Esc here mustn't close Settings.
    if (e.repeat) return;
    if (e.code === "Escape") return stopRecordingKey();
    if (e.code === "CapsLock") {
      keyRefused = true;
      return;
    }
    const key = keyFromEvent(e);
    if (key) void pick(key);
  }

  function onRecordMouse(e: MouseEvent) {
    const key = keyFromEvent(e);
    if (!key) return; // Plain clicks stay clicks.
    e.preventDefault(); // The back button mustn't navigate.
    e.stopPropagation();
    if (e.type === "mousedown") void pick(key);
  }

  function startRecordingKey() {
    keyRefused = false;
    pttError = null;
    recordingKey = true;
    window.addEventListener("keydown", onRecordKey, true);
    window.addEventListener("mousedown", onRecordMouse, true);
    window.addEventListener("mouseup", onRecordMouse, true);
  }

  function stopRecordingKey() {
    recordingKey = false;
    keyRefused = false;
    window.removeEventListener("keydown", onRecordKey, true);
    window.removeEventListener("mousedown", onRecordMouse, true);
    // Keep swallowing the matching mouseup a moment, so Back can't navigate.
    setTimeout(() => window.removeEventListener("mouseup", onRecordMouse, true), 0);
  }

  async function pick(key: string) {
    stopRecordingKey();
    saveError = null;
    try {
      await saveVoice({ ptt_key: key });
    } catch (err) {
      saveError = errText(err);
    }
  }

  async function refreshDevices() {
    try {
      ({ mics, speakers } = await listDevices());
    } catch {
      mics = [];
      speakers = [];
    }
  }

  let opening: Promise<VoiceIo | null> | null = null;

  /** Opens the mic (and speaker) if it isn't open yet; quick clicks share one opening. */
  function ensureIo(): Promise<VoiceIo | null> {
    if (io) return Promise.resolve(io);
    opening ??= openIo().finally(() => (opening = null));
    return opening;
  }

  async function openIo(): Promise<VoiceIo | null> {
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
      opened.onLost((reason) => {
        if (reason !== "disconnected") return;
        error = { text: MIC_GONE, settings: false };
        if (io === opened) stop();
      });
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
      if (io === v || errText(err) === MIC_GONE) error ??= { text: errText(err), settings: false };
    } finally {
      busy = null;
      if (!testing && io === v) stop();
    }
  }

  async function echoCheck() {
    done = null;
    const v = await ensureIo();
    if (!v) return;
    try {
      busy = "echo";
      const [clip] = await Promise.all([record(v, TEST_MS), v.play(beeps(TEST_MS))]);
      busy = "playing";
      if (io === v) await v.play(clip);
      done = "echo";
    } catch (err) {
      if (io === v || errText(err) === MIC_GONE) error ??= { text: errText(err), settings: false };
    } finally {
      busy = null;
      if (!testing && io === v) stop();
    }
  }

  async function setQuality(screen_quality: ScreenQuality) {
    saveError = null;
    try {
      await saveVoice({ screen_quality });
    } catch (err) {
      saveError = errText(err);
    }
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

  <div class="row modes" role="radiogroup" aria-label="Input mode">
    <label><input type="radio" name="voice-mode" checked={voice.settings.mode === "open"} onchange={() => setMode("open")} /> Open mic</label>
    <label><input type="radio" name="voice-mode" checked={voice.settings.mode === "ptt"} onchange={() => setMode("ptt")} /> Push-to-talk</label>
  </div>
  {#if voice.settings.mode === "ptt"}
    <div class="row">
      {#if recordingKey}
        <span class="recording">Press a key or mouse button… (Esc to cancel)</span>
        <button type="button" class="btn ghost" onclick={stopRecordingKey}>Cancel</button>
      {:else}
        <span>Push-to-talk key: <b>{voice.settings.ptt_key ? keyLabel(voice.settings.ptt_key, voice.os) : "None"}</b></span>
        <button type="button" class="btn" onclick={startRecordingKey}>Change</button>
      {/if}
    </div>
    {#if keyRefused}<p class="error">Caps Lock can't be used. Pick another key.</p>{/if}
    {#if ptt === "listening" && !recordingKey}
      <div class="row start">
        <span class="light" aria-label="Push-to-talk held" data-on={held ? "true" : "false"}></span>
        <span class="hint">Hold your key to try it — works while other apps are in front.</span>
      </div>
    {:else if ptt === "needs_permission"}
      <p class="error">Push-to-talk needs the Input Monitoring permission so YaKluu can see your key while a game is in front. In System Settings → Privacy & Security → Input Monitoring, switch YaKluu on. If it's already on, switch it off and on again — macOS forgets after an update. If it still says this, quit and reopen YaKluu.</p>
      <div class="row start">
        <button type="button" class="btn" onclick={() => api.openPrivacy("input_monitoring").catch(() => {})}>Open Input Monitoring settings</button>
        <button type="button" class="btn ghost" onclick={() => listenFor(voice.settings.ptt_key)}>Check again</button>
      </div>
    {:else if ptt === "unsupported"}
      <p class="hint">Push-to-talk isn't available on this computer.</p>
    {/if}
    {#if pttError}<p class="error">{pttError}</p>{/if}
  {/if}

  <label class="row">Microphone
    <select aria-label="Microphone" disabled={busy !== null} value={voice.settings.mic ?? ""} onchange={(e) => choose("mic", e.currentTarget.value)}>
      <option value="">Default</option>
      {#each mics as m (m.deviceId)}<option value={m.deviceId}>{m.label || "Microphone"}</option>{/each}
    </select>
  </label>
  {#if canPickSpeaker}
    <label class="row">Speaker
      <select aria-label="Speaker" disabled={busy !== null} value={voice.settings.speaker ?? ""} onchange={(e) => choose("speaker", e.currentTarget.value)}>
        <option value="">Default</option>
        {#each speakers as s (s.deviceId)}<option value={s.deviceId}>{s.label || "Speaker"}</option>{/each}
      </select>
    </label>
  {:else}
    <p class="hint">Uses your computer's default speaker.</p>
  {/if}
  {#if mics.length === 0 && !io}<p class="hint">Device names show after the mic test asks for the microphone.</p>{/if}

  <label class="row">Screen share quality
    <select aria-label="Screen share quality" disabled={busy !== null} value={voice.settings.screen_quality ?? "1080p60"}
      onchange={(e) => setQuality(e.currentTarget.value as ScreenQuality)}>
      <option value="1080p60">1080p60</option>
      <option value="720p30">720p30</option>
    </select>
  </label>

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
  .buttons, .start { justify-content: flex-start; }
  .modes { justify-content: flex-start; gap: 18px; }
  .modes label { display: flex; align-items: center; gap: 6px; }
  .recording { color: var(--accent); }
  .light { width: 12px; height: 12px; border-radius: 50%; background: var(--panel2); flex: none; transition: background-color 80ms; }
  .light[data-on="true"] { background: var(--ok); box-shadow: 0 0 6px var(--ok); }
  select { max-width: 260px; }
  .meter { flex: 1; height: 8px; border-radius: 4px; background: var(--panel2); overflow: hidden; }
  .meter span { display: block; height: 100%; background: var(--ok); transition: width 60ms linear; }
  .hint { color: var(--dim); font-size: 12px; margin: 0; }
  .status { color: var(--muted); font-size: 12px; margin: 0; }
  .error { color: var(--bad); font-size: 12px; margin: 0; }
</style>
