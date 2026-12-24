<script lang="ts">
  import { onMount } from "svelte";
  import App from "../App.svelte";
  import { errText } from "../lib/api";
  import { app } from "../lib/app.svelte";
  import { useTransport } from "../lib/transport";
  import type { RemoteState } from "../lib/types";
  import Offline from "./Offline.svelte";
  import Pair from "./Pair.svelte";
  import * as push from "./push";
  import { loadClient, remoteTransport, saved, type WebClientLike } from "./remote";

  const REFUSED = "yakluu.refused";

  let phase = $state<"start" | "pair" | "app" | "broken">("start");
  let problem = $state<string | null>(null);
  /** The app has loaded once from the computer (it then keeps what it has while offline). */
  let started = $state(false);

  function offerNotifications(client: WebClientLike) {
    if (!push.pushSupported()) return;
    const vapid = (JSON.parse(client.creds()) as { vapid_public: string }).vapid_public;
    if (Notification.permission === "granted") {
      app.notify = null;
      push.subscribe(vapid).catch(() => {});
      return;
    }
    app.notify = {
      enable: async () => {
        await push.enable(vapid);
        app.notify = null;
      },
    };
  }

  function start(client: WebClientLike) {
    saved.set(client.creds());
    useTransport(remoteTransport(client));
    phase = "app";
    let missed = false;
    client.on_state((json) => {
      const s = JSON.parse(json) as RemoteState;
      app.remote = s;
      if (s.state === "online") {
        saved.set(client.creds());
        if (!started) started = true;
        else if (missed) (app.startupError ? app.init() : app.reload()).catch(() => {});
        missed = false;
        offerNotifications(client);
      } else if (s.state === "offline" || s.state === "waiting") {
        missed = true;
      } else if (s.state === "refused") {
        // Unpaired on the computer: forget it and start over at the pairing screen.
        saved.clear();
        sessionStorage.setItem(REFUSED, s.reason);
        client.close().finally(() => location.reload());
      }
    });
  }

  onMount(async () => {
    navigator.serviceWorker?.addEventListener("message", (e: MessageEvent) => {
      const chat = (e.data as { chat?: string } | null)?.chat;
      if (chat && app.chats.some((c) => c.key === chat)) app.select(chat);
    });
    const creds = saved.get();
    if (!creds) {
      problem = sessionStorage.getItem(REFUSED);
      sessionStorage.removeItem(REFUSED);
      phase = "pair";
      return;
    }
    try {
      const mod = await loadClient();
      start(await mod.connect(creds));
    } catch (e) {
      problem = errText(e);
      phase = "broken";
    }
  });
</script>

{#if phase === "pair"}
  <Pair reason={problem} onpaired={start} />
{:else if phase === "broken"}
  <div class="center"><div class="card"><h2>YaKluu couldn't start</h2><p role="alert">{problem}</p>
    <button class="btn" onclick={() => { saved.clear(); location.reload(); }}>Pair again</button></div></div>
{:else if phase === "app" && started}
  <div class="frame">
    {#if app.remote?.state === "offline"}<Offline since={app.remote.since_ms} />
    {:else if app.remote?.state === "waiting"}<Offline reason={app.remote.reason} />{/if}
    <div class="fill"><App /></div>
  </div>
{:else if app.remote?.state === "offline"}
  <div class="center"><div class="card"><Offline since={app.remote.since_ms} plain /></div></div>
{:else if app.remote?.state === "waiting"}
  <div class="center"><div class="card"><Offline reason={app.remote.reason} plain /></div></div>
{:else}
  <div class="center"><p class="wait">Connecting to your computer…</p></div>
{/if}

<style>
  .frame { display: flex; flex-direction: column; height: 100%; }
  .fill { flex: 1; min-height: 0; }
  .center { height: 100%; display: grid; place-items: center; padding: 24px; text-align: center; }
  .card { max-width: 360px; }
  .wait { color: var(--muted); }
  h2 { font-size: 18px; margin: 0 0 8px; }
  p { color: var(--muted); }
</style>
