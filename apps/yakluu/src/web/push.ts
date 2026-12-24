// Notifications on the phone: Web Push, sent by the computer itself.
import { api } from "../lib/api";

function keyBytes(b64url: string): Uint8Array<ArrayBuffer> {
  const b64 = b64url.replace(/-/g, "+").replace(/_/g, "/").padEnd(Math.ceil(b64url.length / 4) * 4, "=");
  const raw = atob(b64);
  const out = new Uint8Array(new ArrayBuffer(raw.length));
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i);
  return out;
}

export function pushSupported(): boolean {
  return "serviceWorker" in navigator && "PushManager" in window && "Notification" in window;
}

/** Subscribes (or refreshes the subscription) and tells the computer where to push. */
export async function subscribe(vapidPublic: string): Promise<void> {
  if (!vapidPublic) throw "Your computer can't send notifications yet. Update YaKluu on your computer.";
  const reg = await navigator.serviceWorker.ready;
  const key = keyBytes(vapidPublic);
  let sub = await reg.pushManager.getSubscription();
  // Made for a computer this phone was paired with before: this one can't use it.
  const made = sub?.options.applicationServerKey;
  if (sub && made && String(new Uint8Array(made)) !== String(key)) {
    await sub.unsubscribe();
    sub = null;
  }
  sub ??= await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: key });
  await api.pushSubscribe(sub.toJSON());
}

/** Asks for permission (iOS only asks after a tap), then subscribes. */
export async function enable(vapidPublic: string): Promise<void> {
  const perm = await Notification.requestPermission();
  if (perm !== "granted") {
    throw "Notifications are off for YaKluu. Turn them on in the iPhone's Settings → Notifications → YaKluu.";
  }
  await subscribe(vapidPublic);
}
