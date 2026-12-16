// How the UI reaches YaKluu's core: Tauri on the desktop, the paired computer on a phone.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { UiEvent } from "./types";

/** Named arguments, or raw bytes (sent as-is to commands that read raw bodies). */
export type InvokeArgs = Record<string, unknown> | Uint8Array;

export interface Transport {
  invoke<T>(cmd: string, args?: InvokeArgs): Promise<T>;
  /** Calls `cb` for each UI event. */
  listen(cb: (ev: UiEvent) => void): Promise<unknown>;
}

/** The phone web app (a remote control for its computer). */
export const isWeb = import.meta.env.VITE_TARGET === "web";

const tauri: Transport = {
  invoke: (cmd, args) => invoke(cmd, args),
  listen: (cb) => listen<UiEvent>("ui-event", (e) => cb(e.payload)),
};

let current: Transport = tauri;

/** The web app switches to its computer once connected. */
export function useTransport(t: Transport) {
  current = t;
}

export const transport: Transport = {
  invoke: (cmd, args) => current.invoke(cmd, args),
  listen: (cb) => current.listen(cb),
};
