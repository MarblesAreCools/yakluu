<script lang="ts">
  import { emojiPieces } from "../customEmoji.svelte";
  import { pieces } from "../links";
  import type { EmojiRef } from "../types";
  import CustomEmoji from "./CustomEmoji.svelte";

  /** Text with its custom emoji shown as pictures. No spaces of its own: it sits in pre-wrap text. */
  let { text, emojis }: { text: string; emojis?: EmojiRef[] } = $props();
  // Links stay as typed, even with a `:name:` in them.
  const parts = $derived(pieces(text).flatMap((p) => (p.url ? [{ text: p.text, emoji: undefined }] : emojiPieces(p.text, emojis))));
</script>

{#each parts as p, i (i)}{#if p.emoji}<CustomEmoji name={p.emoji.name} hash={p.emoji.hash} />{:else}{p.text}{/if}{/each}
