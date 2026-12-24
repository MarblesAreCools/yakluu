<script lang="ts">
  import { scale } from "svelte/transition";
  import { api, errText } from "../api";
  import { app } from "../app.svelte";
  import { avatarUrl, cropToAvatar } from "../avatar";
  import { d } from "../motion.svelte";
  import Avatar from "./Avatar.svelte";
  import EmojiManager from "./EmojiManager.svelte";
  import Extras from "./Extras.svelte";
  import Modal from "./Modal.svelte";
  import Phones from "./Phones.svelte";
  import Updates from "./Updates.svelte";
  import Voice from "./Voice.svelte";
  import { isWeb } from "../transport";

  let name = $state(app.me?.name ?? "");
  let avatar = $state<string | null>(app.me?.avatar_b64 ?? null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let copied = $state<string | null>(null);
  let loginError = $state<string | null>(null);

  async function pick(e: Event) {
    const input = e.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = ""; // Picking the same file again still triggers a change.
    if (!file) return;
    error = null;
    try {
      avatar = await cropToAvatar(file);
    } catch (err) {
      error = errText(err);
    }
  }

  async function save(e: SubmitEvent) {
    e.preventDefault();
    error = null;
    busy = true;
    try {
      app.me = await api.setProfile(name, avatar);
      app.closeModal();
    } catch (err) {
      error = errText(err);
    } finally {
      busy = false;
    }
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(app.me?.code ?? "");
      copied = "Copied!";
    } catch {
      copied = "Couldn't copy. Select the code and copy it yourself.";
    }
    setTimeout(() => (copied = null), 2500);
  }

  async function toggleLogin() {
    loginError = null;
    try {
      await app.setAutostart(!app.autostart);
    } catch (err) {
      loginError = errText(err);
    }
  }
</script>

<Modal title="Settings" onclose={() => app.closeModal()} width={480}>
  <form onsubmit={save}>
    <div class="pic">
      {#key avatar}
        <div class="picwrap" in:scale={{ start: 0.85, duration: d(180) }}>
          {#if avatar}
            <img class="preview" src={avatarUrl(avatar)} alt="Your profile" />
          {:else}
            <Avatar name={name || "You"} size={88} />
          {/if}
        </div>
      {/key}
      <div class="picbtns">
        <label class="btn">Choose picture<input type="file" accept="image/*" onchange={pick} hidden /></label>
        {#if avatar}<button type="button" class="btn ghost" onclick={() => (avatar = null)}>Remove</button>{/if}
        <span class="hint">Cropped to a square. Both of you see it.</span>
      </div>
    </div>
    <label class="field">Your name
      <input bind:value={name} maxlength="32" placeholder="How you appear to others" />
    </label>

    <div class="section">
      <div class="label">Your contact code</div>
      <div class="code">{app.me?.code}</div>
      <div class="copyrow">
        <button type="button" class="btn" onclick={copy}>Copy my code</button>
        {#if copied}<span class="copied" in:scale={{ start: 0.9, duration: d(140) }}>{copied}</span>{/if}
      </div>
    </div>

    {#if !isWeb}<Phones />{/if}
    {#if !isWeb}<Updates />{/if}
    {#if !isWeb}<Voice />{/if}
    {#if !isWeb}<EmojiManager />{/if}
    {#if !isWeb}<Extras />{/if}

    {#if app.autostart !== null}
      <div class="switchrow">
        <span id="login-label">Open YaKluu when I log in</span>
        <button type="button" class="switch" role="switch" aria-checked={app.autostart} aria-labelledby="login-label" onclick={toggleLogin}>
          <span class="knob"></span>
        </button>
      </div>
      {#if loginError}<div class="error">{loginError}</div>{/if}
    {/if}

    {#if error}<div class="error" role="alert">{error}</div>{/if}
    <div class="actions">
      <button type="button" class="btn ghost" onclick={() => (app.modal = "how")}>How it works</button>
      <span class="sp"></span>
      <button type="button" class="btn ghost" onclick={() => app.closeModal()}>Cancel</button>
      <button class="btn primary" disabled={busy}>Save</button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 16px; margin-top: 14px; }
  .pic { display: flex; align-items: center; gap: 16px; }
  .picwrap { flex: none; }
  .preview { width: 88px; height: 88px; border-radius: 50%; object-fit: cover; box-shadow: 0 0 0 3px var(--panel2); display: block; }
  .picbtns { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .hint { width: 100%; color: var(--dim); font-size: 12px; }
  .section { display: flex; flex-direction: column; gap: 6px; border-top: 1px solid var(--line); padding-top: 14px; }
  .label { color: var(--muted); font-size: 12px; }
  .copyrow { display: flex; align-items: center; gap: 10px; }
  .copied { color: var(--ok); font-size: 12px; }
  .switchrow { display: flex; align-items: center; justify-content: space-between; gap: 12px; border-top: 1px solid var(--line); padding-top: 14px; }
  .switch { width: 42px; height: 24px; border-radius: 12px; border: 0; padding: 0; background: #3a4150; position: relative; flex: none;
    transition: background-color 180ms ease; }
  .switch[aria-checked="true"] { background: var(--ok); }
  .knob { position: absolute; top: 3px; left: 3px; width: 18px; height: 18px; border-radius: 50%; background: #fff;
    transition: transform 180ms cubic-bezier(0.3, 0.7, 0.4, 1.2); }
  .switch[aria-checked="true"] .knob { transform: translateX(18px); }
  .actions { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; }
  .sp { flex: 1; }
</style>
