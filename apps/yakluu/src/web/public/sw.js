// YaKluu's service worker: shows pushes from your computer, and keeps the app's
// own files so it can open without a connection. It never stores messages.
const CACHE = "yakluu-shell-v1";

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => {
  e.waitUntil(
    caches
      .keys()
      .then((keys) => Promise.all(keys.filter((k) => k !== CACHE).map((k) => caches.delete(k))))
      .then(() => self.clients.claim()),
  );
});

// The app's files: network first (so updates arrive), the saved copy when offline.
self.addEventListener("fetch", (e) => {
  const req = e.request;
  if (req.method !== "GET" || new URL(req.url).origin !== self.location.origin) return;
  e.respondWith(
    fetch(req)
      .then((res) => {
        if (res.ok) {
          const copy = res.clone();
          caches.open(CACHE).then((c) => c.put(req, copy));
        }
        return res;
      })
      .catch(() => caches.match(req).then((hit) => hit || caches.match("./"))),
  );
});

// Only ever "New message from X"; iOS requires every push to show something.
self.addEventListener("push", (e) => {
  let p = {};
  try {
    p = e.data ? e.data.json() : {};
  } catch {
    p = {};
  }
  const shown = self.registration.showNotification(p.title || "YaKluu", {
    body: p.body || "New message",
    tag: p.contact || "yakluu",
    data: { contact: p.contact || null },
    icon: "icon-192.png",
  });
  const badge =
    typeof p.total_unread === "number" && self.navigator.setAppBadge
      ? self.navigator.setAppBadge(p.total_unread).catch(() => {})
      : Promise.resolve();
  e.waitUntil(Promise.all([shown, badge]));
});

// Tapping it opens YaKluu on that chat.
self.addEventListener("notificationclick", (e) => {
  e.notification.close();
  const contact = e.notification.data && e.notification.data.contact;
  const url = new URL(contact ? `./?chat=${contact}` : "./", self.registration.scope).href;
  e.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((wins) => {
      const win = wins[0];
      if (win) {
        if (contact) win.postMessage({ chat: contact });
        return win.focus();
      }
      return self.clients.openWindow(url);
    }),
  );
});
