// The phone's link to its computer: the wasm client (or a test double) behind the
// same Transport the desktop app uses for Tauri.
import type { Transport } from "../lib/transport";
import type { UiEvent } from "../lib/types";

/** What the wasm `WebClient` offers (see crates/yakluu-client/src/wasm.rs). */
export interface WebClientLike {
  creds(): string;
  on_event(f: (json: string) => void): void;
  on_state(f: (json: string) => void): void;
  request(cmd: string, argsJson: string): Promise<string>;
  close(): Promise<unknown>;
}

export interface ClientModule {
  pair(secretHex: string, code: string, name: string): Promise<WebClientLike>;
  connect(credsJson: string): Promise<WebClientLike>;
  /** The computer a pairing code points at ("ABCD 1234"); throws if it isn't one. */
  computerOf(code: string): string;
}

let loaded: Promise<ClientModule> | undefined;

export function loadClient(): Promise<ClientModule> {
  const fake = (window as unknown as { __YAKLUU_FAKE_CLIENT__?: ClientModule }).__YAKLUU_FAKE_CLIENT__;
  if (fake) return Promise.resolve(fake);
  loaded ??= (async () => {
    // Built by scripts/build-wasm.sh; missing in builds that skip it.
    const mods = import.meta.glob("./pkg/yakluu_client.js");
    const load = mods["./pkg/yakluu_client.js"];
    if (!load) throw new Error("This copy of YaKluu was built without its connection module.");
    const m = (await load()) as {
      default: () => Promise<unknown>;
      WebClient: { pair: ClientModule["pair"]; connect: ClientModule["connect"] };
      computer_of: (code: string) => string;
    };
    await m.default();
    return {
      pair: (s, c, n) => m.WebClient.pair(s, c, n),
      connect: (j) => m.WebClient.connect(j),
      computerOf: (c) => m.computer_of(c),
    };
  })();
  return loaded;
}

export function remoteTransport(client: WebClientLike): Transport {
  const listeners = new Set<(ev: UiEvent) => void>();
  client.on_event((json) => {
    const ev = JSON.parse(json) as UiEvent;
    for (const cb of listeners) cb(ev);
  });
  return {
    async invoke<T>(cmd: string, args: Record<string, unknown> = {}) {
      const out = await client.request(cmd, JSON.stringify(args));
      return JSON.parse(out) as T;
    },
    async listen(cb) {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
  };
}

const CREDS = "yakluu.pairing";

export const saved = {
  get: () => localStorage.getItem(CREDS),
  set: (json: string) => localStorage.setItem(CREDS, json),
  clear: () => localStorage.removeItem(CREDS),
};

/** A fresh random key for this phone, hex. */
export function newSecret(): string {
  const b = crypto.getRandomValues(new Uint8Array(32));
  return Array.from(b, (x) => x.toString(16).padStart(2, "0")).join("");
}
