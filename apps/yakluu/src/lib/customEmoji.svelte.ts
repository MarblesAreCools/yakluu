// Custom emoji: which ones each chat offers, and their pictures by hash.
import { api } from "./api";
import type { CustomEmoji, EmojiRef } from "./types";

/** Pictures asked for at once: a phone's link to its computer can't take hundreds. */
const AT_ONCE = 4;
const NAME = /:([a-z0-9_]{2,28}(?:~2)?):/y;

class CustomEmojis {
  /** What each chat offers: mine, then theirs. */
  lists = $state<Record<string, CustomEmoji[]>>({});
  /** Pictures here, as data URLs. */
  urls = $state<Record<string, string>>({});
  /** Asked for but not on the computer yet: asked again when something changes. */
  private missing = new Set<string>();
  private asked = new Set<string>();
  /** Arrived while being asked for: a "not here" answer is already out of date. */
  private arrivedSince = new Set<string>();
  private queue: string[] = [];
  private busy = 0;

  async load(contact: string) {
    this.lists[contact] ??= [];
    try {
      this.lists[contact] = await api.customEmojis(contact);
    } catch {
      // An older computer app doesn't have them; the standard ones still work.
    }
  }

  /** Makes sure the picture gets loaded, once. */
  want(hash: string) {
    if (this.asked.has(hash)) return;
    this.asked.add(hash);
    this.queue.push(hash);
    this.pump();
  }

  /** One picture arrived on the computer. */
  arrived(hash: string) {
    if (this.missing.delete(hash)) {
      this.asked.delete(hash);
      this.want(hash);
    } else if (this.asked.has(hash) && !this.urls[hash]) this.arrivedSince.add(hash);
  }

  /** Someone's list changed, or a phone is connected again. */
  refresh() {
    for (const contact of Object.keys(this.lists)) this.load(contact);
    const again = [...this.missing];
    this.missing.clear();
    for (const h of again) {
      this.asked.delete(h);
      this.want(h);
    }
  }

  private pump() {
    while (this.busy < AT_ONCE && this.queue.length) {
      const hash = this.queue.shift()!;
      this.busy++;
      api
        .emojiImage(hash)
        .then(
          (url) => {
            if (url) this.urls[hash] = url;
            else if (this.arrivedSince.has(hash)) this.queue.push(hash);
            else this.missing.add(hash);
            this.arrivedSince.delete(hash);
          },
          () => this.missing.add(hash),
        )
        .finally(() => {
          this.busy--;
          this.pump();
        });
    }
  }
}

export const customEmojis = new CustomEmojis();

export type TextPiece = { text: string; emoji?: undefined } | { text: string; emoji: EmojiRef };

/** Splits text at the `:name:`s it has pictures for (the same way the core finds them). */
export function emojiPieces(text: string, refs: EmojiRef[] | undefined): TextPiece[] {
  if (!refs?.length) return [{ text }];
  const out: TextPiece[] = [];
  let from = 0;
  let at = text.indexOf(":");
  while (at >= 0) {
    NAME.lastIndex = at;
    const m = NAME.exec(text);
    const emoji = m && refs.find((r) => r.name === m[1]);
    if (emoji) {
      if (at > from) out.push({ text: text.slice(from, at) });
      out.push({ text: m[0], emoji });
      from = at + m[0].length;
      at = text.indexOf(":", from);
    } else at = text.indexOf(":", at + 1);
  }
  if (from < text.length) out.push({ text: text.slice(from) });
  return out;
}
