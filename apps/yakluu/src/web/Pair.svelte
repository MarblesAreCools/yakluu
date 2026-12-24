<script lang="ts">
  import Icon from "../lib/components/Icon.svelte";
  import jsQR from "jsqr";
  import { onDestroy } from "svelte";
  import { errText } from "../lib/api";
  import { loadClient, newSecret, type WebClientLike } from "./remote";

  let { reason = null, onpaired }: { reason?: string | null; onpaired: (c: WebClientLike) => void } = $props();

  const PREFIX = "yakluu-pair:";
  let code = $state("");
  let computer = $state<string | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let scanning = $state(false);
  let video = $state<HTMLVideoElement>();
  let stream: MediaStream | null = null;
  let frame = 0;

  const guessName = () => {
    const ua = navigator.userAgent;
    return /iPhone/.test(ua) ? "iPhone" : /iPad/.test(ua) ? "iPad" : /Android/.test(ua) ? "Android phone" : "Phone";
  };
  let name = $state(guessName());
  // iOS: notifications only work once YaKluu is on the Home Screen.
  const notInstalled = (navigator as Navigator & { standalone?: boolean }).standalone === false;

  async function check(text: string) {
    error = null;
    computer = null;
    const t = text.trim();
    if (!t) return;
    try {
      const mod = await loadClient();
      computer = mod.computerOf(t);
    } catch (e) {
      error = t.toLowerCase().startsWith(PREFIX) ? "That code has a typo. Copy it again from your computer." : errText(e);
    }
  }

  async function scan() {
    error = null;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment" } });
    } catch {
      error = "YaKluu can't use the camera. Allow it in Settings, or paste the code instead.";
      return;
    }
    scanning = true;
    await Promise.resolve();
    if (!video) return;
    video.srcObject = stream;
    await video.play().catch(() => {});
    const canvas = document.createElement("canvas");
    const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
    const tick = () => {
      if (!scanning || !video) return;
      if (video.videoWidth) {
        canvas.width = video.videoWidth;
        canvas.height = video.videoHeight;
        ctx.drawImage(video, 0, 0);
        const found = jsQR(ctx.getImageData(0, 0, canvas.width, canvas.height).data, canvas.width, canvas.height);
        if (found?.data.toLowerCase().startsWith(PREFIX)) {
          stopScan();
          code = found.data;
          check(code);
          return;
        }
      }
      frame = requestAnimationFrame(tick);
    };
    frame = requestAnimationFrame(tick);
  }

  function stopScan() {
    scanning = false;
    cancelAnimationFrame(frame);
    stream?.getTracks().forEach((t) => t.stop());
    stream = null;
  }

  async function pair() {
    if (!computer || busy) return;
    busy = true;
    error = null;
    try {
      const mod = await loadClient();
      const client = await mod.pair(newSecret(), code.trim(), name.trim() || guessName());
      onpaired(client);
    } catch (e) {
      error = errText(e);
    } finally {
      busy = false;
    }
  }

  onDestroy(stopScan);
</script>

<div class="pair">
  <div class="card">
    <div class="brand"><div class="lock"><Icon name="lock" size={14} /></div>YaKluu</div>
    <h1>Pair with your computer</h1>
    <p class="muted">On your computer, open YaKluu → Settings → Phones → Pair a phone. Then scan the code it shows.</p>
    {#if reason}<p class="warn" role="alert">{reason}</p>{/if}
    {#if notInstalled}
      <p class="tip">First add YaKluu to your Home Screen: tap Share, then “Add to Home Screen”, and open it from there. Notifications only work that way.</p>
    {/if}

    {#if scanning}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video bind:this={video} playsinline muted class="cam"></video>
      <button class="btn" onclick={stopScan}>Cancel</button>
    {:else}
      <button class="btn primary" onclick={scan}><Icon name="camera" /> Scan QR code</button>
    {/if}

    <label class="lbl" for="code">Or paste the code</label>
    <textarea id="code" rows="3" placeholder="yakluu-pair:…" bind:value={code} oninput={() => check(code)}></textarea>

    {#if computer}
      <div class="confirm">
        <p>This pairs with the computer <b class="id">{computer}</b>. Your computer shows the same ID under the QR code.</p>
        <label class="lbl" for="name">Name for this phone</label>
        <input id="name" maxlength="40" bind:value={name} />
        <button class="btn primary" disabled={busy} onclick={pair}>{busy ? "Pairing…" : "Pair"}</button>
      </div>
    {/if}
    {#if error}<p class="err" role="alert">{error}</p>{/if}
  </div>
</div>

<style>
  .pair { height: 100%; overflow-y: auto; display: flex; justify-content: center;
    padding: calc(24px + env(safe-area-inset-top)) 20px calc(24px + env(safe-area-inset-bottom)); }
  .card { width: 100%; max-width: 420px; display: flex; flex-direction: column; gap: 10px; }
  .brand { font-weight: 700; display: flex; align-items: center; gap: 8px; }
  .lock { width: 22px; height: 22px; border-radius: 6px; background: linear-gradient(135deg, var(--accent), #b28cff); display: grid; place-items: center; font-size: 12px; }
  h1 { font-size: 22px; margin: 8px 0 0; }
  .muted { color: var(--muted); margin: 0; }
  .tip { background: var(--panel2); border-radius: 10px; padding: 10px 12px; margin: 0; font-size: 14px; }
  .warn { color: #f6cf7f; margin: 0; }
  .err { color: var(--bad); margin: 0; }
  .cam { width: 100%; border-radius: 12px; background: #000; aspect-ratio: 1; object-fit: cover; }
  .lbl { color: var(--dim); font-size: 12px; text-transform: uppercase; letter-spacing: 0.6px; margin-top: 8px; }
  textarea, input { background: var(--panel); border: 1px solid var(--line); border-radius: 10px; color: var(--text); padding: 10px 12px;
    font: inherit; font-size: 16px; resize: none; }
  .confirm { display: flex; flex-direction: column; gap: 10px; }
  .confirm p { margin: 8px 0 0; }
  .id { font-family: ui-monospace, monospace; letter-spacing: 1px; }
</style>
