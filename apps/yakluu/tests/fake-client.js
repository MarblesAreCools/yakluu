// A stand-in for the wasm phone client in UI tests: it answers requests from the
// mock backend (mock-backend.js, injected first) as if a computer did.
(() => {
  const T = window.__TAURI_INTERNALS__;
  const stateCbs = [];
  let state = { state: "online" };
  const creds = JSON.stringify({ secret: "11".repeat(32), computer: "22".repeat(32), vapid_public: window.__MOCK_CONFIG__?.vapid ?? "" });
  const client = {
    creds: () => creds,
    on_event(f) {
      const handler = T.transformCallback((p) => f(JSON.stringify(p.payload)));
      T.invoke("plugin:event|listen", { event: "ui-event", handler });
    },
    on_state(f) {
      stateCbs.push(f);
      f(JSON.stringify(state));
    },
    async request(cmd, args) {
      if (state.state !== "online") throw "Your computer is offline. Sending is paused until it's back.";
      const out = await T.invoke(cmd, JSON.parse(args));
      return JSON.stringify(out ?? null);
    },
    async close() {},
  };
  const isCode = (c) => /^yakluu-pair:[0-9A-Z]{20,}$/i.test(c.trim());
  window.__fake = {
    paired: [],
    setState(s) {
      state = s;
      for (const f of stateCbs) f(JSON.stringify(s));
    },
  };
  window.__YAKLUU_FAKE_CLIENT__ = {
    computerOf(code) {
      if (!isCode(code)) throw "That isn't a YaKluu pairing code.";
      return "2222 2222";
    },
    async pair(secret, code, name) {
      if (!isCode(code)) throw "That isn't a YaKluu pairing code.";
      window.__fake.paired.push({ secret, code, name });
      return client;
    },
    async connect() {
      return client;
    },
  };
})();
