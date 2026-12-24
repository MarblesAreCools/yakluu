# Custom emoji Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans.

**Goal:** Personal emoji that both people can use in messages and reactions.
**Architecture:** `yakluu-core` owns names, references, storage and sync; the app makes
the pictures and exposes commands; the page renders `:name:` from each message's references.
**Spec:** docs/superpowers/specs/2026-12-24-custom-emoji-design.md

## Global Constraints
- Picture ≤ 512 KB and ≤ 512×512; stills fit 128×128; names `[a-z0-9_]{2,28}`, `~2` on a clash.
- ≤ 200 per person, ≤ 40 references per message. Reaction text ≤ 32 bytes.
- Old apps: every new field is `serde(default)`; new frames are skippable.

## Review Focus
- The other app is older, then updates: it must get the emoji without anyone doing anything.
- Both people have a `:cat:` with different pictures.
- An emoji is deleted or renamed after being used in messages, edits and reactions.
- A hostile peer: huge lists, unasked pictures, wrong hashes, endless reaction names.
- `10:30:45`, links and `::` in ordinary text stay as typed.

### Task 1: Core — `emoji.rs`, model, store V6, apply
- `EmojiRef{name, hash}`; `valid_name`, `clean_name`, `names_in(text, known)`,
  `resolve(text, existing, usable)`, `usable(store, contact) -> Vec<Usable{emoji, mine}>`, `check_image`.
- `emojis: Vec<EmojiRef>` on `Message`, `Snapshot`, `EventBody::Msg`, `EventBody::Edit`; `custom: Option<hash>` on `React`.
- Store: `my_emojis`, `contact_emojis`, `add_my_emoji`, `rename_my_emoji`, `remove_my_emoji`,
  `set_contact_emojis`, `emoji_image`, `save_emoji_image`, `missing_emoji_images`, `sweep_emoji_images`.
### Task 2: Core — sync
- Frames `Emojis{list}`, `WantEmoji{hash}`, `EmojiImage{hash, data}`; `UiEvent::Emojis{contact}`; `Messenger::emojis_changed()`.
- Tests on two real nodes.
### Task 3: App (Rust)
- `emojis.rs`: `make_picture`, commands `my_emojis`, `custom_emojis(contact)`, `emoji_image(hash)`,
  `emoji_add(paths)`, `emoji_rename(name, to)`, `emoji_remove(name)`. Phones: `custom_emojis`, `emoji_image`.
### Task 4: Page
- `customEmoji.svelte.ts`, `EmojiText.svelte`, `CustomEmoji.svelte`, `EmojiManager.svelte`; picker sections; Playwright.
### Task 5: README, full suites, final review, merge
