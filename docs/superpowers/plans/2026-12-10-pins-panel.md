# Pins Panel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans.

**Goal:** A header 📌 button that lists every pinned message in the chat, with unpin and jump-to.
**Architecture:** New store query + Tauri command; app state `pins[contact]` loaded on chat open and kept current from message events; a `PinsPanel.svelte` popover.
**Tech Stack:** Rust (yakluu-core store, Tauri command), Svelte 5, Playwright with mock backend.
**Spec:** docs/superpowers/specs/2026-12-10-pins-panel-design.md

## Global Constraints
- Copy: button title "Pinned messages"; empty state "No pinned messages yet. Right-click a message and choose Pin message."
- `npm run build` passes `svelte-check --fail-on-warnings`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo check -p yakluu --release`.

## Review Focus
1. A pin far back in history (not loaded) appears in the panel and the count → `pins_panel_lists_old_pins`.
2. Jumping to an unloaded pin loads older pages until it's visible → `pin_jump_loads_history`.
3. Pin/unpin by the other person updates the open panel live → `pins_update_live`.
4. Deleted pinned message disappears from the list → covered in `pins_update_live`.
5. Switching chats shows that chat's pins only → `pins_update_live`.

### Task 1: Store + command
**Files:** `crates/yakluu-core/src/store.rs`, `apps/yakluu/src-tauri/src/commands.rs`, `lib.rs`, `build.rs`, `capabilities/default.json`
**Produces:** `Store::pinned(&self, contact: &Key) -> Result<Vec<Message>, StoreError>` (newest `pin_ts` first); command `pinned(contact: String) -> Result<Vec<MessageView>, String>`.
- [ ] Test `pinned_lists_all_pins_newest_pin_first` in store.rs: 3 pinned among 200 messages, pinned in order b, a, c by pin_ts → returns [c, a, b]; other contact's pins excluded. Run, FAIL, implement, PASS. Commit.

### Task 2: UI
**Files:** Create `apps/yakluu/src/lib/components/PinsPanel.svelte`; modify `Chat.svelte`, `Message.svelte` (`data-id`, flash), `app.svelte.ts` (`pins`, `loadPins`, `jumpTo`), `api.ts` (`pinned`), `tests/mock-backend.js` (`pinned`), `tests/ui.spec.ts`.
- [ ] Tests `pins_panel_lists_old_pins`, `pin_jump_loads_history`, `pins_update_live` (FAIL first), implement, PASS, full suite green, screenshot `pins_panel`. Commit.

### Task 3: Verify and push
- [ ] Full suites, clippy, release check; push `stage-pins`; final review; ask the user before merging.
