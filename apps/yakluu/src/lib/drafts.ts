// What was being written in each chat when it was left, until the app closes.
import type { Chip } from "./components/AttachChips.svelte";
import type { MessageView } from "./types";

export interface Draft {
  text: string;
  chips: Chip[];
  replyTo: MessageView | null;
  editing: MessageView | null;
}

export const drafts = new Map<string, Draft>();
