// Typed wrappers around the Rust commands. Errors arrive as plain strings.
import { isWeb, transport } from "./transport";
import type { ContactView, DeviceView, InitialState, Me, MessageView, PairOffer, UiEvent } from "./types";

const invoke = <T>(cmd: string, args?: Record<string, unknown>) => transport.invoke<T>(cmd, args);

export const api = {
  getState: () => invoke<InitialState>("get_state"),
  addContact: (code: string, nickname: string | null) =>
    invoke<{ safety_number: string; contact: ContactView }>("add_contact", { code, nickname }),
  messages: (contact: string, before: string | null = null) =>
    invoke<MessageView[]>("messages", { contact, before }),
  send: (contact: string, body: string, replyTo: string | null) =>
    invoke<MessageView>("send", { contact, body, replyTo }),
  edit: (id: string, body: string) => invoke<MessageView>("edit", { id, body }),
  delete: (id: string) => invoke<null>("delete", { id }),
  react: (id: string, emoji: string, on: boolean) =>
    invoke<MessageView>("react", { id, emoji, on }),
  pin: (id: string, pinned: boolean) => invoke<MessageView>("pin", { id, pinned }),
  setProfile: (name: string, avatarB64: string | null) =>
    invoke<Me>("set_profile", { name, avatarB64 }),
  dismissFirstRun: () => (isWeb ? Promise.resolve(null) : invoke<null>("dismiss_first_run")),
  pinned: (contact: string) => invoke<MessageView[]>("pinned", { contact }),
  markRead: (contact: string) => invoke<null>("mark_read", { contact }),
  setViewing: (contact: string | null) => invoke<null>("set_viewing", { contact }),
  setBadge: (count: number) => (isWeb ? webBadge(count) : invoke<null>("set_badge", { count })),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (on: boolean) => invoke<boolean>("set_autostart", { on }),
  onUiEvent: (cb: (ev: UiEvent) => void) => transport.listen(cb),
  // Phones (desktop only).
  pairStart: () => invoke<PairOffer>("pair_start"),
  pairCancel: () => invoke<null>("pair_cancel"),
  devices: () => invoke<DeviceView[]>("devices"),
  removeDevice: (key: string) => invoke<null>("remove_device", { key }),
  getKeepAwake: () => invoke<boolean>("get_keep_awake"),
  setKeepAwake: (on: boolean) => invoke<boolean>("set_keep_awake", { on }),
  // Phone only: where this computer sends notifications (null stops them).
  pushSubscribe: (subscription: unknown) => invoke<null>("push_subscribe", { subscription }),
};

/** The home-screen icon's badge (Badging API), where the browser has it. */
async function webBadge(count: number): Promise<null> {
  const nav = navigator as Navigator & { setAppBadge?: (n: number) => Promise<void>; clearAppBadge?: () => Promise<void> };
  if (count > 0) await nav.setAppBadge?.(count);
  else await nav.clearAppBadge?.();
  return null;
}

export const PAGE = 50;
export const RETAIN = 1000;

/** Turns whatever a command threw into text for the user. */
export function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "Something went wrong.";
}
