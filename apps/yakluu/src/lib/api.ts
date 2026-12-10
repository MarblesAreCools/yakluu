// Typed wrappers around the Rust commands. Errors arrive as plain strings.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { ContactView, InitialState, Me, MessageView, UiEvent } from "./types";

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
  dismissFirstRun: () => invoke<null>("dismiss_first_run"),
  pinned: (contact: string) => invoke<MessageView[]>("pinned", { contact }),
  markRead: (contact: string) => invoke<null>("mark_read", { contact }),
  setViewing: (contact: string | null) => invoke<null>("set_viewing", { contact }),
  setBadge: (count: number) => invoke<null>("set_badge", { count }),
  getAutostart: () => invoke<boolean>("get_autostart"),
  setAutostart: (on: boolean) => invoke<boolean>("set_autostart", { on }),
  onUiEvent: (cb: (ev: UiEvent) => void) => listen<UiEvent>("ui-event", (e) => cb(e.payload)),
};

export const PAGE = 50;
export const RETAIN = 1000;

/** Turns whatever a command threw into text for the user. */
export function errText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return "Something went wrong.";
}
