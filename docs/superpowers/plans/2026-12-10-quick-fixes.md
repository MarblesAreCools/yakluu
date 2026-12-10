# Quick Fixes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Type anywhere into the message box, a Discord-style right-click menu on messages, a slimmer hover toolbar, no webview context menu, and an unread badge on the Dock/taskbar icon.

**Architecture:** Frontend-only for typing and menus (Svelte 5 components in `apps/yakluu/src`), tested with Playwright against the mock backend. The badge is one Rust command, `set_badge(count)`, called from an `$effect` on the unread total; platform code lives in `src-tauri/src/badge.rs`.

**Tech Stack:** Svelte 5 runes, TypeScript, Playwright 1.63, Tauri 2.13 (`set_badge_label` on macOS, `set_overlay_icon` on Windows), Rust.

**Spec:** `docs/superpowers/specs/2026-12-10-quick-fixes-design.md`

## Global Constraints

- Quick reactions, in order: 👍 ❤️ 😂 😮 😢 🔥 (same `QUICK` list the toolbar uses today).
- Badge text: none at 0, "1"–"9", then "9+".
- Delete always asks for confirmation; the dialog title is "Delete this message?".
- Every animated element uses `d()` from `lib/motion.svelte.ts` so reduced motion is honoured.
- `npm run build` (svelte-check --fail-on-warnings) and all Playwright tests stay green; `cargo clippy -D warnings` stays clean.

## Review Focus

1. Menu opened near the right or bottom edge must stay fully inside the window → test `menu_stays_inside_window` (Task 2).
2. Typing while a dialog is open must not leak into the chat box → test `type_anywhere_skips_dialogs` (Task 1).
3. Cmd/Ctrl+C with selected message text must copy, not jump to the box → covered in `type_anywhere_goes_to_box` (Task 1).
4. Opening the menu then the message being deleted by the peer must close the menu, not crash → test `menu_closes_when_message_removed` (Task 2).
5. Unread total changing rapidly (backlog) must end with the right badge → test `badge_follows_unread_total` (Task 3).

---

### Task 1: Type anywhere

**Files:**
- Modify: `apps/yakluu/src/lib/components/Chat.svelte` (window keydown handler)
- Test: `apps/yakluu/tests/ui.spec.ts`

**Interfaces:** none new.

- [ ] **Step 1: Write the failing tests**

```ts
test("type_anywhere_goes_to_box", async ({ page }) => {
  // open Sofía, click the header (box loses focus), press "h", "i"
  // expect box value "hi" and box focused
  // select a message's text, press ControlOrMeta+c: box value unchanged ("hi"), box not focused
});
test("type_anywhere_skips_dialogs", async ({ page }) => {
  // open Settings, type "x" into nowhere (click dialog heading first, then press x)
  // expect chat box value "" after closing Settings
});
```

- [ ] **Step 2: Run, expect both to fail.** `npx playwright test --trace off -g type_anywhere`
- [ ] **Step 3: Implement** a `<svelte:window onkeydown>` in `Chat.svelte`: if `app.modal` is set, the event target is an input/textarea/contenteditable, any of `ctrlKey/metaKey/altKey` is held, or `e.key.length !== 1`, do nothing; otherwise focus the box (the browser then inserts the character because focus moves before the default action, so do not `preventDefault`).
- [ ] **Step 4: Run, expect pass.** Same command.
- [ ] **Step 5: Commit** `feat(ui): type anywhere to start a message`

### Task 2: Message menu and slimmer toolbar

**Files:**
- Create: `apps/yakluu/src/lib/components/MessageMenu.svelte`
- Create: `apps/yakluu/src/lib/components/ConfirmDelete.svelte`
- Modify: `apps/yakluu/src/lib/components/Message.svelte` (oncontextmenu, toolbar → react / reply / ⋯)
- Modify: `apps/yakluu/src/lib/components/Chat.svelte` (owns menu + confirm state)
- Modify: `apps/yakluu/src/App.svelte` (block the default context menu outside text fields)
- Test: `apps/yakluu/tests/ui.spec.ts` (update `react_pin_reply_flow`, `delete_own_message_asks_then_removes`, `no_overlap_at_min_window` to the new UI)

**Interfaces:**
- `MessageMenu` props: `{ m: MessageView; x: number; y: number; onclose: () => void; onreply; onedit; onpin; ondelete; onreact: (emoji: string, on: boolean) => void }`. Rendered with `role="menu"`, items `role="menuitem"`, reactions row first.
- `Message` gains prop `onmenu: (x: number, y: number) => void`, called by right-click (`clientX/Y`) and by the ⋯ button (its bottom-left corner). Its own delete-confirm and inline emoji picker are removed.
- `ConfirmDelete` props: `{ onconfirm: () => void; oncancel: () => void }`, built on `Modal` (title "Delete this message?", buttons "Cancel" and red "Delete").

- [ ] **Step 1: Write the failing tests**

```ts
test("right_click_menu_actions", async ({ page }) => {
  // right-click Sofía's message → menu visible with items Reply, Pin message, Copy text, and no Edit/Delete
  // click ❤️ in the menu → message shows reaction "❤️ 1", menu closed
  // right-click own message → has Edit message and Delete message
  // click Delete message → dialog "Delete this message?" → Delete → message gone, 1 delete call
});
test("menu_keyboard_and_escape", async ({ page }) => {
  // open via the ⋯ button; ArrowDown moves focus to the first item; Escape closes and focus returns to ⋯
});
test("menu_stays_inside_window", async ({ page }) => {
  // viewport 760x520; right-click at (755, 515) on the last message
  // menu bounding box fully inside 0..760 x 0..520
});
test("menu_closes_when_message_removed", async ({ page }) => {
  // open menu on a received message, emit message_removed for it → menu gone, no page error
});
test("no_browser_menu_outside_text", async ({ page }) => {
  // dispatch contextmenu on the sidebar → event.defaultPrevented true; on the message box → false
});
```

- [ ] **Step 2: Run, expect fail.** `npx playwright test --trace off -g "menu|right_click"`
- [ ] **Step 3: Implement.** Menu position: place at (x, y), then after mount clamp to `window.innerWidth/innerHeight` minus its size and an 8px margin. Close on Escape, `pointerdown` outside, window `blur`, list scroll, and when `m.id` is no longer in `app.messages[contact]`. Copy text uses `navigator.clipboard.writeText(m.body)` and shows the existing toast "Copied". Animation: `scale` from 0.96 with `d(120)`. App-level `oncontextmenu`: `preventDefault()` unless the target is an `input`, `textarea` or contenteditable.
- [ ] **Step 4: Run all UI tests, expect pass.** `npm run build && npx playwright test --trace off`
- [ ] **Step 5: Look at screenshots** of the open menu at min window size; no overlap with the compose box.
- [ ] **Step 6: Commit** `feat(ui): right-click message menu, slimmer toolbar`

### Task 3: Unread badge on the app icon

**Files:**
- Create: `apps/yakluu/src-tauri/src/badge.rs`
- Create: `apps/yakluu/src-tauri/icons/badge/{1..9,9plus}.png` (32×32 red circle, white bold text; generated once, committed)
- Modify: `apps/yakluu/src-tauri/src/lib.rs` (register command), `build.rs` + `capabilities/default.json` (`set_badge`), `Cargo.toml` (tauri feature `image-png`)
- Modify: `apps/yakluu/src/lib/api.ts`, `apps/yakluu/src/App.svelte`, `apps/yakluu/tests/mock-backend.js`
- Test: `badge.rs` unit tests; `apps/yakluu/tests/ui.spec.ts`

**Interfaces:**
- Rust: `pub fn badge_text(count: u32) -> Option<String>`; `#[tauri::command] pub fn set_badge(app: AppHandle, count: u32) -> Result<(), String>` (macOS: `set_badge_label(badge_text)`, Windows: `set_overlay_icon` with the matching PNG or `None`, others: no-op).
- TS: `api.setBadge(count: number): Promise<null>`; `app.unreadTotal` getter (sum of `unread`).

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn badge_text_caps_at_nine() {
    assert_eq!(badge_text(0), None);
    assert_eq!(badge_text(1).as_deref(), Some("1"));
    assert_eq!(badge_text(9).as_deref(), Some("9"));
    assert_eq!(badge_text(10).as_deref(), Some("9+"));
}
```

```ts
test("badge_follows_unread_total", async ({ page }) => {
  // Sofía selected, window blurred; receive 3 from Pablo and 2 from Sofía → last set_badge count 5
  // select Pablo → last count 2; focus window on Sofía → last count 0
});
```

- [ ] **Step 2: Run, expect fail.** `cargo test -p yakluu badge` and `npx playwright test --trace off -g badge`
- [ ] **Step 3: Implement**; generate the PNGs with a one-off script (not committed) and `include_bytes!` them.
- [ ] **Step 4: Run, expect pass**, plus `cargo clippy --workspace --all-targets -- -D warnings` and `cargo check -p yakluu --target x86_64-pc-windows-gnu`.
- [ ] **Step 5: Commit** `feat(app): unread count on the Dock and taskbar icon`

### Task 4: Real-app check and merge

- [ ] Run the debug app under Xvfb: right-click a message, type anywhere, no crash in the log.
- [ ] Full suites green; push branch `quick-fixes`; CI green (repo is public now, builds are free).
- [ ] Ask the user before merging into `main`.
