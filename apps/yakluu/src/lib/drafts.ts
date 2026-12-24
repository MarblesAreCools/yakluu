// What was being written in each chat when it was left, until the app closes.
import type { Chip } from "./components/AttachChips.svelte";
import type { MessageView } from "./types";

/** What an edit put aside: it comes back once the edit is done. */
export interface Aside {
  text: string;
  replyTo: MessageView | null;
}

export interface Draft extends Aside {
  chips: Chip[];
  editing: MessageView | null;
  aside: Aside | null;
}

/** `d` as it is now that messages may be gone (`still` says): an edit of one isn't an edit any more. */
export function found(d: Draft, still: (m: MessageView | null) => MessageView | null): Draft {
  const now = { ...d, replyTo: still(d.replyTo), editing: still(d.editing) };
  return d.editing && !now.editing ? { ...now, ...join(now, d.aside), aside: null } : now;
}

const join = (a: Aside, b: Aside | null): Aside => ({
  text: [a.text, b?.text].filter(Boolean).join("\n"),
  replyTo: a.replyTo ?? b?.replyTo ?? null,
});

export const drafts = new Map<string, Draft>();
/** Chats that are open now: they take back what couldn't be sent. */
export const open = new Map<string, (d: Draft) => void>();

/** `back`, which couldn't be sent, together with what's been written since. */
export function together(back: Draft, now: Draft): Draft {
  const chips = [...back.chips.filter((c) => !now.chips.some((x) => x.id === c.id)), ...now.chips];
  // An edit under way goes on; what came back waits behind it.
  if (now.editing) return { ...now, chips, aside: join(back, now.aside) };
  if (back.editing) return { ...back, chips, aside: join(back.aside ?? { text: "", replyTo: null }, now) };
  return { ...join(back, now), chips, editing: null, aside: null };
}

/** Something couldn't be sent: back it goes, to where it was written. */
export function giveBack(chat: string, back: Draft) {
  const here = open.get(chat);
  if (here) return here(back);
  const left = drafts.get(chat);
  drafts.set(chat, left ? together(back, left) : back);
}
