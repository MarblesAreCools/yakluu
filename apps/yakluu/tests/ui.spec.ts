import { test, expect, type Page } from "@playwright/test";
import { recordWebm } from "./webm";
import { PNG } from "pngjs";
import { fileURLToPath } from "node:url";
import { readFileSync } from "node:fs";

const MOCK = fileURLToPath(new URL("./mock-backend.js", import.meta.url));
// The shipped app's Content-Security-Policy, so tests fail where the real app would.
// http://media.test stands in for the app's media host in the video tests.
const CSP: string = JSON.parse(
  readFileSync(fileURLToPath(new URL("../src-tauri/tauri.conf.json", import.meta.url)), "utf8"),
).app.security.csp.replaceAll("http://yakluu-media.localhost", "http://yakluu-media.localhost http://media.test");
const SOFIA_KEY = "aa".repeat(32);
const RELAY_COPY =
  "Connected through backup relay: slower connection, calls limited to 720p. Messages are still end-to-end encrypted.";

const sofia = (state = "direct") => ({
  key: SOFIA_KEY,
  code: "yakluu:sofia-code",
  name: "Sofía",
  avatar_b64: null,
  state,
  safety_number: "48213 90127 55309 11846",
  kept: 412,
});

async function open(page: Page, cfg: Record<string, unknown> = {}) {
  page.on("dialog", (d) => {
    throw new Error(`unexpected dialog: ${d.message()}`);
  });
  await page.addInitScript((c) => {
    (window as any).__MOCK_CONFIG__ = c;
  }, cfg);
  await page.addInitScript({ path: MOCK });
  await page.route("**/*", async (route) => {
    if (route.request().resourceType() !== "document") return route.fallback();
    const res = await route.fetch();
    await route.fulfill({ response: res, headers: { ...res.headers(), "content-security-policy": CSP } });
  });
  await page.goto("/");
}

async function withSofia(page: Page, state = "direct") {
  await open(page, { first_run: false, contacts: [sofia(state)] });
  await page.getByRole("button", { name: /Sofía/ }).click();
}

// Let enter animations finish so screenshots show the settled UI.
async function shot(page: Page, name: string) {
  await page.waitForTimeout(450);
  await page.screenshot({ path: `test-results/${name}.png` });
}

const calls = (page: Page, cmd: string) =>
  page.evaluate((c) => (window as any).__mock.calls.filter((x: any) => x.cmd === c), cmd);

async function sendText(page: Page, text: string) {
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.fill(text);
  await box.press("Enter");
}

test("first_run_shows_how_it_works", async ({ page }) => {
  await open(page, { first_run: true });
  const how = page.getByRole("dialog", { name: /How YaKluu works/ });
  await expect(how).toBeVisible();
  await expect(how).toContainText("End-to-end encrypted");
  await expect(how).toContainText("Nothing in a message can run");
  await expect(how).not.toContainText("Screenshots");
  await shot(page, "first_run_how_it_works");
  await how.getByRole("button", { name: "Got it" }).click();
  await expect(how).toBeHidden();
  expect(await calls(page, "dismiss_first_run")).toHaveLength(1);
});

test("add_contact_shows_safety_number", async ({ page }) => {
  await open(page, { first_run: false });
  await page.getByRole("button", { name: "Add contact" }).first().click();
  const dlg = page.getByRole("dialog", { name: "Add a contact" });
  await expect(dlg).toContainText("yakluu:mycode-0000-0000");

  await dlg.getByLabel("Their code").fill("yakluu:mycode-0000-0000");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg).toContainText("That's your own code. Paste your partner's code.");

  await dlg.getByLabel("Their code").fill("yakluu:sofia-code");
  await dlg.getByLabel("Nickname").fill("Sofía");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg).toContainText("48213 90127 55309 11846");
  await expect(dlg).toContainText("Compare safety numbers with Sofía");
  await shot(page, "add_contact_safety_number");
  await dlg.getByRole("button", { name: "They match" }).click();
  await expect(dlg).toBeHidden();
  await expect(page.getByRole("button", { name: /Sofía/ })).toBeVisible();
});

test("send_message_appears_with_waiting_then_delivered", async ({ page }) => {
  await withSofia(page);
  await sendText(page, "hola from the US 🇺🇸");
  const msg = page.locator(".msg", { hasText: "hola from the US" });
  await expect(msg).toBeVisible();
  await expect(msg).toContainText("waiting");
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("");
  await expect(page.getByText("413 / 1000 messages kept · pinned and files don't count")).toBeVisible();
  await page.evaluate(() => (window as any).__mock.deliverAll());
  await expect(msg).toContainText("✓✓ delivered");
  await page.evaluate((k) => (window as any).__mock.receive(k, "buenos días ☀️"), SOFIA_KEY);
  await expect(page.locator(".msg", { hasText: "buenos días" })).toBeVisible();
  await shot(page, "chat_direct");
});

test("html_in_message_is_shown_as_text", async ({ page }) => {
  await withSofia(page);
  const evil = "<img src=x onerror=alert(1)>";
  await sendText(page, evil);
  await page.evaluate(
    ([k, b]) => (window as any).__mock.receive(k, b),
    [SOFIA_KEY, "<script>alert(2)</script><b>bold?</b>"],
  );
  await expect(page.locator(".msg", { hasText: evil })).toBeVisible();
  await expect(page.locator(".msg", { hasText: "<b>bold?</b>" })).toBeVisible();
  await expect(page.locator(".msgs img")).toHaveCount(0);
  await expect(page.locator(".msgs b")).toHaveCount(0);
  await expect(page.locator(".msgs script")).toHaveCount(0);
});

test("relay_banner_appears_and_toast_on_restore", async ({ page }) => {
  await withSofia(page);
  await expect(page.getByText(RELAY_COPY)).toBeHidden();
  await page.evaluate((k) => (window as any).__mock.connection(k, "relay"), SOFIA_KEY);
  await expect(page.getByText(RELAY_COPY)).toBeVisible();
  await expect(page.locator(".badge", { hasText: "RELAY" }).first()).toBeVisible();
  await shot(page, "chat_relay");
  await page.evaluate((k) => (window as any).__mock.connection(k, "direct"), SOFIA_KEY);
  await expect(page.getByText(RELAY_COPY)).toBeHidden();
  await expect(page.getByRole("status").filter({ hasText: "Direct connection restored" })).toBeVisible();
  await shot(page, "toast_direct_restored");
});

test("reduced_motion_disables_animation", async ({ page }) => {
  await withSofia(page);
  await sendText(page, "moving");
  const msg = page.locator(".msg", { hasText: "moving" });
  await expect(msg).toBeVisible();
  const duration = () => msg.evaluate((el) => getComputedStyle(el).transitionDuration);
  expect(await duration()).not.toBe("0s");
  await page.emulateMedia({ reducedMotion: "reduce" });
  await expect.poll(duration).toBe("0s");
});

test("avatar_upload_resizes_to_256", async ({ page }) => {
  await open(page, { first_run: false });
  await page.getByRole("button", { name: "Settings" }).click();
  const dlg = page.getByRole("dialog", { name: "Settings" });

  const png = new PNG({ width: 1000, height: 600 });
  for (let i = 0; i < png.data.length; i += 4) {
    png.data[i] = (i / 4) % 256;
    png.data[i + 1] = 120;
    png.data[i + 2] = 200;
    png.data[i + 3] = 255;
  }
  await dlg.locator("input[type=file]").setInputFiles({
    name: "wide.png",
    mimeType: "image/png",
    buffer: PNG.sync.write(png),
  });
  await expect(dlg.locator("img.preview")).toBeVisible();
  await dlg.getByLabel("Your name").fill("Marco");
  await dlg.getByRole("button", { name: "Save" }).click();
  await expect(dlg).toBeHidden();

  const [call] = await calls(page, "set_profile");
  const b64: string = call.args.avatarB64;
  expect(b64.length * 0.75).toBeLessThanOrEqual(300 * 1024);
  const dims = await page.evaluate(async (data) => {
    const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
    const bmp = await createImageBitmap(new Blob([bytes]));
    return [bmp.width, bmp.height];
  }, b64);
  expect(dims).toEqual([256, 256]);
  await expect(page.locator(".me img")).toBeVisible();
  await shot(page, "avatar_set");
});

test("startup_error_screen", async ({ page }) => {
  await open(page, { startup_error: "Your message database couldn't be unlocked." });
  await expect(page.getByRole("alert")).toContainText("Your message database couldn't be unlocked.");
  await expect(page.getByRole("button", { name: "Add contact" })).toHaveCount(0);
  await shot(page, "startup_error");
});

test("react_pin_reply_flow", async ({ page }) => {
  await withSofia(page);
  await page.evaluate((k) => (window as any).__mock.receive(k, "flight lands 7:40am 🛬"), SOFIA_KEY);
  const theirs = page.locator(".msg", { hasText: "flight lands" });
  await theirs.hover();
  await theirs.getByTitle("Add reaction").click();
  await page.getByRole("dialog", { name: "Emoji" }).getByRole("button", { name: "red heart", exact: true }).click();
  await expect(theirs.locator(".react")).toHaveText("❤️ 1");
  await theirs.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Pin message" }).click();
  await expect(theirs).toContainText("📌 pinned");
  await expect(page.locator(".pinbar")).toContainText("flight lands 7:40am");
  await theirs.hover();
  await theirs.getByTitle("Reply").click();
  await expect(page.getByText(/Replying to “flight lands/)).toBeVisible();
  await sendText(page, "I'll be there!");
  const mine = page.locator(".msg", { hasText: "I'll be there!" });
  await expect(mine.locator(".reply")).toContainText("flight lands");
  const [send] = await calls(page, "send");
  expect(send.args.replyTo).not.toBeNull();
  await mine.hover();
  await shot(page, "react_pin_reply");
});

// ---- Polish: one dialog, unread, scrolling, overlap, settings ---------------

const PABLO_KEY = "cc".repeat(32);
const pablo = () => ({ ...sofia(), key: PABLO_KEY, name: "Pablo", code: "yakluu:pablo", kept: 3 });

function history(contact: string, n: number, start = Date.now() - n * 60_000) {
  return Array.from({ length: n }, (_, i) => ({
    id: (i + 1).toString(16).padStart(32, "0").replace(/^0/, contact[0]),
    contact, from_me: i % 2 === 0, ts: start + i * 60_000, body: `older message ${i}`,
    reply_to: null, edited: false, pinned: false, status: i % 2 === 0 ? "delivered" : "received", reactions: [],
  }));
}

/** Fails if any two visible elements matching the selectors overlap, or anything spills off-screen. */
async function assertNoOverlap(page: Page, selectors: string[]) {
  const problems = await page.evaluate((sels) => {
    const boxes: { s: string; r: DOMRect }[] = [];
    for (const s of sels)
      for (const el of document.querySelectorAll(s)) {
        const r = el.getBoundingClientRect();
        const cs = getComputedStyle(el);
        if (r.width && r.height && cs.visibility !== "hidden" && Number(cs.opacity) > 0.05) boxes.push({ s, r });
      }
    const out: string[] = [];
    for (let i = 0; i < boxes.length; i++)
      for (let j = i + 1; j < boxes.length; j++) {
        const a = boxes[i].r, b = boxes[j].r;
        const ix = Math.min(a.right, b.right) - Math.max(a.left, b.left);
        const iy = Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top);
        if (ix > 1 && iy > 1) out.push(`${boxes[i].s} overlaps ${boxes[j].s}`);
      }
    for (const { s, r } of boxes)
      if (r.right > innerWidth + 1 || r.bottom > innerHeight + 1 || r.left < -1) out.push(`${s} is off-screen`);
    if (document.documentElement.scrollWidth > innerWidth) out.push("page scrolls sideways");
    return out;
  }, selectors);
  expect(problems).toEqual([]);
}

test("only_one_dialog_at_a_time", async ({ page }) => {
  await open(page, { first_run: false });
  await page.getByRole("button", { name: "Settings" }).click();
  await page.getByRole("dialog", { name: "Settings" }).getByRole("button", { name: "How it works" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(1);
  await expect(page.getByRole("dialog", { name: /How YaKluu works/ })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  // Opening one dialog while another is up replaces it instead of stacking.
  await page.getByRole("button", { name: "Add contact" }).first().click();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("dialog_focus_and_escape", async ({ page }) => {
  await open(page, { first_run: false });
  const opener = page.getByRole("button", { name: "Add contact" }).first();
  await opener.click();
  await expect(page.getByLabel("Their code")).toBeFocused();
  // Tab stays inside the dialog.
  for (let i = 0; i < 8; i++) await page.keyboard.press("Tab");
  expect(await page.evaluate(() => !!document.activeElement?.closest("[role=dialog]"))).toBe(true);
  await page.keyboard.press("Escape");
  await expect(opener).toBeFocused();
});

test("unread_badge_and_preview", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), pablo()] });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await page.evaluate((k) => (window as any).__mock.receive(k, "are you up?"), PABLO_KEY);
  const pabloRow = page.getByRole("button", { name: /Pablo/ });
  await expect(pabloRow.locator(".unread")).toHaveText("1");
  await expect(pabloRow).toContainText("are you up?");
  // Pablo now has the newest message, so he moves to the top.
  await expect(page.locator(".dm").first()).toContainText("Pablo");
  await shot(page, "unread");
  await pabloRow.click();
  await expect(pabloRow.locator(".unread")).toHaveCount(0);
  await expect(page.locator(".msg", { hasText: "are you up?" })).toBeVisible();
});

test("history_loads_for_chat_that_got_message_first", async ({ page }) => {
  await open(page, {
    first_run: false,
    contacts: [sofia(), pablo()],
    messages: { [PABLO_KEY]: history(PABLO_KEY, 3) },
  });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await page.evaluate((k) => (window as any).__mock.receive(k, "new one"), PABLO_KEY);
  await page.getByRole("button", { name: /Pablo/ }).click();
  await expect(page.locator(".msg")).toHaveCount(4);
  await expect(page.locator(".msg").first()).toContainText("older message 0");
  await expect(page.locator(".msg").last()).toContainText("new one");
});

test("new_messages_pill_when_scrolled_up", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia()], messages: { [SOFIA_KEY]: history(SOFIA_KEY, 40) } });
  const list = page.locator(".msgs");
  await expect(page.locator(".msg")).toHaveCount(40);
  await list.evaluate((el) => el.scrollTo({ top: 0 }));
  await page.evaluate((k) => (window as any).__mock.receive(k, "psst, down here"), SOFIA_KEY);
  const pill = page.getByRole("button", { name: /New message/ });
  await expect(pill).toBeVisible();
  await assertNoOverlap(page, [".pill", ".compose", ".counter"]);
  await shot(page, "new_message_pill");
  await pill.click();
  await expect(pill).toBeHidden();
  await expect(page.locator(".msg", { hasText: "psst, down here" })).toBeInViewport();
});

test("no_overlap_at_min_window", async ({ page }) => {
  await page.setViewportSize({ width: 760, height: 520 });
  const longName = "Sofía Valentina de los Ángeles García-Fernández";
  const msgs = history(SOFIA_KEY, 6);
  msgs[5].body = "supercalifragilisticexpialidocious".repeat(8);
  msgs[4].body = "line\n".repeat(6) + "end";
  msgs[3].pinned = true;
  msgs[3].reactions = [{ emoji: "❤️", mine: false }, { emoji: "😂", mine: true }];
  await open(page, {
    first_run: false,
    contacts: [{ ...sofia("relay"), name: longName }, pablo()],
    messages: { [SOFIA_KEY]: msgs },
  });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await expect(page.locator(".banner")).toBeVisible();
  await page.evaluate((k) => (window as any).__mock.connection(k, "direct"), SOFIA_KEY);
  await expect(page.getByRole("status")).toBeVisible();
  await page.waitForTimeout(400);
  await assertNoOverlap(page, [".side", ".head", ".pinbar", ".msgs", ".counter", ".compose", ".toast"]);
  await assertNoOverlap(page, [".head .who", ".head .stack"]);
  await assertNoOverlap(page, [".msg"]);
  // Hovering a message shows its toolbar without covering any other message.
  for (const i of [3, 5]) {
    const m = page.locator(".msg").nth(i);
    await m.hover();
    await expect(m.locator(".actions")).toBeVisible();
    const clash = await m.evaluate((el) => {
      const bar = el.querySelector(".actions")!.getBoundingClientRect();
      const list = el.closest(".msgs")!.getBoundingClientRect();
      const others = [...document.querySelectorAll(".msg")].filter((o) => o !== el);
      const hit = others.some((o) => {
        const r = o.getBoundingClientRect();
        return Math.min(r.right, bar.right) - Math.max(r.left, bar.left) > 1 &&
          Math.min(r.bottom, bar.bottom) - Math.max(r.top, bar.top) > 1;
      });
      return { hit, inside: bar.left >= list.left - 1 && bar.right <= list.right + 1 };
    });
    expect(clash).toEqual({ hit: false, inside: true });
  }
  await shot(page, "min_window");
  // Dialogs fit in the small window too.
  await page.getByRole("button", { name: "Settings" }).click();
  await assertNoOverlap(page, ["[role=dialog]"]);
  await shot(page, "min_window_settings");
});

test("launch_at_login_toggle", async ({ page }) => {
  await open(page, { first_run: false, autostart: true });
  await page.getByRole("button", { name: "Settings" }).click();
  const toggle = page.getByRole("switch", { name: "Open YaKluu when I log in" });
  await expect(toggle).toBeChecked();
  await toggle.click();
  await expect(toggle).not.toBeChecked();
  const [call] = await calls(page, "set_autostart");
  expect(call.args.on).toBe(false);
  // The code can be copied from Settings too.
  await expect(page.getByRole("dialog", { name: "Settings" })).toContainText("yakluu:mycode-0000-0000");
});

test("delete_own_message_asks_then_removes", async ({ page }) => {
  await withSofia(page);
  await sendText(page, "delete me");
  const m = page.locator(".msg", { hasText: "delete me" });
  await m.hover();
  await m.getByTitle("More").click();
  await page.getByRole("menuitem", { name: "Delete message" }).click();
  const confirm = page.getByRole("dialog", { name: "Delete this message?" });
  await confirm.getByRole("button", { name: "Cancel" }).click();
  await expect(m).toHaveCount(1);
  await m.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Delete message" }).click();
  await confirm.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(m).toHaveCount(0);
  await expect(page.getByText("412 / 1000 messages kept")).toBeVisible();
});

// ---- Races and stale state ----------------------------------------------------

test("update_to_unloaded_message_keeps_paging_and_count", async ({ page }) => {
  const msgs = history(SOFIA_KEY, 120);
  await open(page, { first_run: false, contacts: [{ ...sofia(), kept: 120 }], messages: { [SOFIA_KEY]: msgs } });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await expect(page.locator(".msg")).toHaveCount(50);
  // The partner reacts to an old message that isn't loaded yet.
  await page.evaluate((id) => (window as any).__mock.update(id, { reactions: [{ emoji: "❤️", mine: false }] }), msgs[5].id);
  await expect(page.getByText("120 / 1000 messages kept")).toBeVisible();
  const list = page.locator(".msgs");
  for (let i = 0; i < 6 && (await page.locator(".msg").count()) < 120; i++) {
    await list.evaluate((el) => el.scrollTo({ top: 0 }));
    await page.waitForTimeout(250);
  }
  await expect(page.locator(".msg")).toHaveCount(120);
  await expect(page.locator(".msg", { hasText: "older message 5" }).locator(".react")).toHaveText("❤️ 1");
});

test("enter_twice_sends_once", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia()], delay: { send: 300 } });
  await page.getByRole("button", { name: /Sofía/ }).click();
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.fill("hello");
  await box.press("Enter");
  await box.press("Enter");
  await expect(page.locator(".msg", { hasText: "hello" })).toHaveCount(1);
  await page.waitForTimeout(400);
  expect(await calls(page, "send")).toHaveLength(1);
});

test("typing_during_send_is_kept", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia()], delay: { send: 300 } });
  await page.getByRole("button", { name: /Sofía/ }).click();
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.fill("first");
  await box.press("Enter");
  await box.pressSequentially("second");
  await expect(page.locator(".msg", { hasText: "first" })).toHaveCount(1);
  await expect(box).toHaveValue("second");
});

test("delete_during_older_load_stays_deleted", async ({ page }) => {
  const msgs = history(SOFIA_KEY, 120);
  await open(page, { first_run: false, contacts: [sofia()], messages: { [SOFIA_KEY]: msgs }, delay: { messages: 0 } });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await expect(page.locator(".msg")).toHaveCount(50);
  await page.evaluate(() => ((window as any).__mock.delay.messages = 500));
  await page.locator(".msgs").evaluate((el) => el.scrollTo({ top: 0 }));
  await page.waitForTimeout(100);
  await page.evaluate(
    ([contact, id]) => (window as any).__mock.emit("ui-event", { type: "message_removed", contact, id }),
    [SOFIA_KEY, msgs[110].id],
  );
  await expect(page.locator(".msg")).toHaveCount(99);
  await expect(page.locator(".msg", { hasText: "older message 110" })).toHaveCount(0);
});

test("reports_the_chat_on_screen", async ({ page }) => {
  await withSofia(page);
  await expect.poll(async () => (await calls(page, "set_viewing")).at(-1)?.args.contact).toBe(SOFIA_KEY);
  await page.getByRole("button", { name: "Settings" }).click();
  await expect.poll(async () => (await calls(page, "set_viewing")).at(-1)?.args.contact).toBeNull();
});

// ---- Quick fixes ---------------------------------------------------------------

test("type_anywhere_goes_to_box", async ({ page }) => {
  await withSofia(page);
  await page.evaluate((k) => (window as any).__mock.receive(k, "copy me please"), SOFIA_KEY);
  const box = page.getByPlaceholder(/Message Sofía/);
  await page.locator(".head").first().click();
  await expect(box).not.toBeFocused();
  await page.keyboard.press("h");
  await page.keyboard.press("i");
  await expect(box).toHaveValue("hi");
  await expect(box).toBeFocused();
  // Selecting message text and copying must not jump to the box.
  await page.locator(".head").first().click();
  await page.locator(".msg .text", { hasText: "copy me please" }).selectText();
  await page.keyboard.press("ControlOrMeta+c");
  await expect(box).not.toBeFocused();
  await expect(box).toHaveValue("hi");
});

test("type_anywhere_skips_dialogs", async ({ page }) => {
  await withSofia(page);
  await page.getByRole("button", { name: "Settings" }).click();
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("heading").click();
  await page.keyboard.press("x");
  await page.keyboard.press("Escape");
  await expect(dlg).toBeHidden();
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("");
});

test("right_click_menu_actions", async ({ page }) => {
  await withSofia(page);
  await page.evaluate((k) => (window as any).__mock.receive(k, "dinner at 8?"), SOFIA_KEY);
  const theirs = page.locator(".msg", { hasText: "dinner at 8?" });
  await theirs.click({ button: "right" });
  const menu = page.getByRole("menu");
  await expect(menu).toBeVisible();
  for (const name of ["Reply", "Pin message", "Copy text"])
    await expect(menu.getByRole("menuitem", { name })).toBeVisible();
  await expect(menu.getByRole("menuitem", { name: "Edit message" })).toHaveCount(0);
  await expect(menu.getByRole("menuitem", { name: "Delete message" })).toHaveCount(0);
  await shot(page, "message_menu");
  await menu.getByTitle("React ❤️").click();
  await expect(menu).toBeHidden();
  await expect(theirs.locator(".react")).toHaveText("❤️ 1");

  await sendText(page, "yes!");
  const mine = page.locator(".msg", { hasText: "yes!" });
  await mine.click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: "Edit message" })).toBeVisible();
  await menu.getByRole("menuitem", { name: "Delete message" }).click();
  await page.getByRole("dialog", { name: "Delete this message?" }).getByRole("button", { name: "Delete", exact: true }).click();
  await expect(mine).toHaveCount(0);
  expect(await calls(page, "delete")).toHaveLength(1);
});

test("menu_keyboard_and_escape", async ({ page }) => {
  await withSofia(page);
  await page.evaluate((k) => (window as any).__mock.receive(k, "keyboard user"), SOFIA_KEY);
  const m = page.locator(".msg", { hasText: "keyboard user" });
  await m.hover();
  const more = m.getByTitle("More");
  await more.click();
  await page.keyboard.press("ArrowDown");
  await expect(page.getByRole("menuitem", { name: "Reply" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("menu")).toBeHidden();
  await expect(more).toBeFocused();
});

test("menu_stays_inside_window", async ({ page }) => {
  await page.setViewportSize({ width: 760, height: 520 });
  await withSofia(page);
  await sendText(page, "edge case");
  const m = page.locator(".msg", { hasText: "edge case" });
  const b = (await m.locator(".bub").boundingBox())!;
  await page.mouse.click(b.x + b.width - 2, b.y + b.height - 2, { button: "right" });
  const r = (await page.getByRole("menu").boundingBox())!;
  expect(r.x).toBeGreaterThanOrEqual(0);
  expect(r.y).toBeGreaterThanOrEqual(0);
  expect(r.x + r.width).toBeLessThanOrEqual(760);
  expect(r.y + r.height).toBeLessThanOrEqual(520);
});

test("menu_closes_when_message_removed", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", (e) => errors.push(e.message));
  await withSofia(page);
  const id = await page.evaluate((k) => (window as any).__mock.receive(k, "soon gone"), SOFIA_KEY);
  await page.locator(".msg", { hasText: "soon gone" }).click({ button: "right" });
  await expect(page.getByRole("menu")).toBeVisible();
  await page.evaluate(([contact, id]) => (window as any).__mock.emit("ui-event", { type: "message_removed", contact, id }), [SOFIA_KEY, id]);
  await expect(page.getByRole("menu")).toBeHidden();
  expect(errors).toEqual([]);
  // Typing anywhere still works afterwards.
  await page.locator(".head").click();
  await page.keyboard.type("hi");
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("hi");
});

test("no_browser_menu_outside_text", async ({ page }) => {
  await withSofia(page);
  const prevented = (sel: string) =>
    page.locator(sel).first().evaluate((el) => {
      const ev = new MouseEvent("contextmenu", { bubbles: true, cancelable: true });
      el.dispatchEvent(ev);
      return ev.defaultPrevented;
    });
  expect(await prevented(".side")).toBe(true);
  expect(await prevented("textarea")).toBe(false);
});

test("badge_follows_unread_total", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), pablo()] });
  const badge = async () => {
    const all = await calls(page, "set_badge");
    return (all.at(-1) as { args: { count: number } } | undefined)?.args.count;
  };
  const receive = (key: string, body: string) =>
    page.evaluate(([k, b]) => (window as any).__mock.receive(k, b), [key, body]);
  await page.getByRole("button", { name: /Sofía/ }).click();
  await expect.poll(badge).toBe(0);
  await page.evaluate(() => window.dispatchEvent(new Event("blur")));
  for (const b of ["a", "b", "c"]) await receive(PABLO_KEY, b);
  for (const b of ["d", "e"]) await receive(SOFIA_KEY, b);
  await expect.poll(badge).toBe(5);
  await page.getByRole("button", { name: /Pablo/ }).click();
  await expect.poll(badge).toBe(2);
  await receive(PABLO_KEY, "f");
  await expect.poll(badge).toBe(3);
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await expect.poll(badge).toBe(2);
  await page.getByRole("button", { name: /Sofía/ }).click();
  await expect.poll(badge).toBe(0);
});

test("confirm_keeps_focus_after_menu", async ({ page }) => {
  await withSofia(page);
  await sendText(page, "oops typo");
  await page.getByPlaceholder(/Message Sofía/).fill("half typed");
  const m = page.locator(".msg", { hasText: "oops typo" });
  await m.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Delete message" }).click();
  const dialog = page.getByRole("dialog", { name: "Delete this message?" });
  await expect.poll(() => page.evaluate(() => !!document.activeElement?.closest('[role="dialog"]'))).toBe(true);
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(m).toHaveCount(1);
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("half typed");
});

test("space_still_presses_buttons", async ({ page }) => {
  await withSofia(page);
  await page.getByRole("button", { name: "Settings" }).focus();
  await page.keyboard.press("Space");
  await expect(page.getByRole("dialog")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("");
});

test("menu_survives_incoming_message", async ({ page }) => {
  await withSofia(page);
  for (let i = 0; i < 30; i++) await page.evaluate(([k, i]) => (window as any).__mock.receive(k, "line " + i), [SOFIA_KEY, i]);
  await page.locator(".msg", { hasText: "line 29" }).click({ button: "right" });
  await expect(page.getByRole("menu")).toBeVisible();
  await page.evaluate((k) => (window as any).__mock.receive(k, "new one"), SOFIA_KEY);
  await expect(page.locator(".msg", { hasText: "new one" })).toBeVisible();
  await page.waitForTimeout(500);
  await expect(page.getByRole("menu")).toBeVisible();
  // A real scroll by the user still closes it.
  await page.locator(".msgs").hover();
  await page.mouse.wheel(0, -400);
  await expect(page.getByRole("menu")).toBeHidden();
});

/** 120 messages from Sofía where #3 (far back, not loaded) and #110 are pinned, #3 pinned last. */
async function withOldPins(page: Page) {
  const msgs = history(SOFIA_KEY, 120);
  Object.assign(msgs[3], { pinned: true, pin_ts: 2, body: "the old pin" });
  Object.assign(msgs[110], { pinned: true, pin_ts: 1, body: "the recent pin" });
  await open(page, { first_run: false, contacts: [sofia()], messages: { [SOFIA_KEY]: msgs } });
  return msgs;
}

test("pins_panel_lists_old_pins", async ({ page }) => {
  await withOldPins(page);
  await expect(page.locator(".msg", { hasText: "the old pin" })).toHaveCount(0); // not loaded
  const button = page.getByRole("button", { name: /Pinned messages/ });
  await expect(button).toContainText("2");
  await expect(page.locator(".pinbar")).toContainText("the old pin");
  await button.click();
  const panel = page.getByRole("dialog", { name: "Pinned messages" });
  await expect(panel.locator(".pin")).toHaveText([/the old pin/, /the recent pin/]);
  await shot(page, "pins_panel");
  await panel.locator(".pin", { hasText: "the recent pin" }).getByRole("button", { name: "Unpin" }).click();
  await expect(panel.locator(".pin")).toHaveCount(1);
  await expect(button).toContainText("1");
  await page.keyboard.press("Escape");
  await expect(panel).toBeHidden();
  await expect(button).toBeFocused();
});

test("pin_jump_loads_history", async ({ page }) => {
  await withOldPins(page);
  await page.locator(".pinbar").click();
  const panel = page.getByRole("dialog", { name: "Pinned messages" });
  await panel.locator(".pin", { hasText: "the old pin" }).click();
  await expect(panel).toBeHidden();
  const target = page.locator(".msg", { hasText: "the old pin" });
  await expect(target).toBeInViewport();
  await expect(target).toHaveClass(/flash/);
});

test("pins_update_live", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), pablo()] });
  await page.getByRole("button", { name: /Sofía/ }).click();
  const id = await page.evaluate((k) => (window as any).__mock.receive(k, "pin me later"), SOFIA_KEY);
  const button = page.getByRole("button", { name: /Pinned messages/ });
  await button.click();
  const panel = page.getByRole("dialog", { name: "Pinned messages" });
  await expect(panel).toContainText("No pinned messages yet");
  // She pins it while the panel is open.
  await page.evaluate((id) => (window as any).__mock.update(id, { pinned: true, pin_ts: 5 }), id);
  await expect(panel.locator(".pin")).toHaveText([/pin me later/]);
  // She deletes it.
  await page.evaluate(([contact, id]) => (window as any).__mock.emit("ui-event", { type: "message_removed", contact, id }), [SOFIA_KEY, id]);
  await expect(panel.locator(".pin")).toHaveCount(0);
  // Pablo's chat has its own (empty) pins.
  await page.evaluate((id) => (window as any).__mock.update(id, { pinned: true }), id);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: /Pablo/ }).click();
  await expect(page.getByRole("button", { name: /Pinned messages/ })).not.toContainText(/\d/);
});

test("pin_button_toggles_panel", async ({ page }) => {
  await withOldPins(page);
  const button = page.getByRole("button", { name: /Pinned messages/ });
  const panel = page.getByRole("dialog", { name: "Pinned messages" });
  // Opened from the bar, closed with the 📌 button.
  await page.locator(".pinbar").click();
  await expect(panel).toBeVisible();
  await button.click();
  await expect(panel).toBeHidden();
  // Like macOS, where clicking a button doesn't focus it.
  await button.click();
  await expect(panel).toBeVisible();
  await page.locator(".compose textarea").focus();
  await button.click();
  await expect(panel).toBeHidden();
});

test("unread_comes_from_the_computer", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), { ...pablo(), unread: 3 }] });
  const pabloRow = page.getByRole("button", { name: /Pablo/ });
  await expect(pabloRow.locator(".unread")).toHaveText("3");
  // Read on the phone: the computer says so.
  await page.evaluate((k) => (window as any).__mock.emit("ui-event", { type: "unread", contact: k, count: 0 }), PABLO_KEY);
  await expect(pabloRow.locator(".unread")).toHaveCount(0);
  // Opening a chat tells the computer it was read.
  await page.evaluate((k) => (window as any).__mock.emit("ui-event", { type: "unread", contact: k, count: 2 }), PABLO_KEY);
  await pabloRow.click();
  expect((await calls(page, "mark_read")).map((c: any) => c.args.contact)).toContain(PABLO_KEY);
});

// ---- Settings → Phones ---------------------------------------------------------

const PHONE_KEY = "ee".repeat(32);
const phoneDevice = (online = true) => ({ key: PHONE_KEY, name: "Test iPhone", added_at: Date.UTC(2026, 11, 1), online });

async function openPhones(page: Page, cfg: Record<string, unknown> = {}) {
  await open(page, { first_run: false, contacts: [sofia()], ...cfg });
  await page.getByRole("button", { name: "Settings" }).click();
  return page.getByRole("dialog", { name: "Settings" });
}

test("pair_a_phone_shows_qr_and_expires", async ({ page }) => {
  const dlg = await openPhones(page, { pair_ttl_ms: 3000 });
  await dlg.getByRole("button", { name: "Pair a phone" }).click();
  const offer = dlg.getByRole("group", { name: "Pairing code" });
  await expect(offer.getByLabel("QR code for pairing").locator("svg")).toBeVisible();
  await expect(offer).toContainText("ABCD 1234");
  await expect(offer).toContainText(/Expires in 0:0\d/);
  await shot(page, "phones_pairing");

  // Expired codes say so and offer a new one.
  await expect(offer).toContainText("This code expired.", { timeout: 6000 });
  await offer.getByRole("button", { name: "Make a new code" }).click();
  await expect(offer.getByLabel("QR code for pairing")).toBeVisible();
  expect(await calls(page, "pair_start")).toHaveLength(2);

  // The phone pairs: the code goes away and the phone is listed.
  await page.evaluate(() => (window as any).__mock.addDevice({ name: "Test iPhone" }));
  await expect(offer).toHaveCount(0);
  await expect(dlg.getByRole("status")).toHaveText("Test iPhone is paired.");
  await expect(dlg.getByText("Connected now")).toBeVisible();

  // Closing Settings with a code up cancels it.
  await dlg.getByRole("button", { name: "Pair a phone" }).click();
  await page.keyboard.press("Escape");
  await expect.poll(async () => (await calls(page, "pair_cancel")).length).toBe(1);
});

test("remove_phone_asks_then_removes", async ({ page }) => {
  const dlg = await openPhones(page, { devices: [phoneDevice(false)] });
  await expect(dlg.getByText("Test iPhone")).toBeVisible();
  await expect(dlg.getByText("Paired Dec 1, 2026")).toBeVisible();

  await dlg.getByRole("button", { name: "Remove Test iPhone" }).click();
  await expect(dlg.getByText("Remove Test iPhone? It's disconnected right away.")).toBeVisible();
  await dlg.getByRole("button", { name: "Cancel" }).first().click();
  expect(await calls(page, "remove_device")).toHaveLength(0);
  await expect(dlg.getByText("Test iPhone")).toBeVisible();

  await dlg.getByRole("button", { name: "Remove Test iPhone" }).click();
  await dlg.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(dlg.getByText("Test iPhone")).toHaveCount(0);
  const removed = await calls(page, "remove_device");
  expect(removed).toHaveLength(1);
  expect(removed[0].args.key).toBe(PHONE_KEY);
});

test("keep_awake_toggle", async ({ page }) => {
  // Only offered once a phone is paired.
  let dlg = await openPhones(page);
  await expect(dlg.getByText("Pair a phone")).toBeVisible();
  await expect(dlg.getByRole("switch", { name: /Keep this computer awake/ })).toHaveCount(0);

  dlg = await openPhones(page, { devices: [phoneDevice()] });
  const sw = dlg.getByRole("switch", { name: "Keep this computer awake while phones are paired" });
  await expect(sw).toHaveAttribute("aria-checked", "true");
  await shot(page, "phones_settings");
  await sw.click();
  await expect(sw).toHaveAttribute("aria-checked", "false");
  const set = await calls(page, "set_keep_awake");
  expect(set.at(-1)!.args.on).toBe(false);
});

// ---- Emoji picker ----

test("picker_inserts_at_cursor", async ({ page }) => {
  await withSofia(page);
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.fill("ab");
  await box.evaluate((el: HTMLTextAreaElement) => el.setSelectionRange(1, 1));
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await expect(picker).toBeVisible();
  await picker.getByRole("button", { name: "grinning face", exact: true }).click();
  await expect(box).toHaveValue("a😀b");
  // Stays open for more; the cursor sits after the emoji.
  await expect(picker).toBeVisible();
  await picker.getByRole("button", { name: "grinning face", exact: true }).click();
  await expect(box).toHaveValue("a😀😀b");
  await shot(page, "emoji_picker");
  await page.keyboard.press("Escape");
  await expect(picker).toBeHidden();
  await expect(box).toBeFocused();
});

test("picker_search_and_recent", async ({ page }) => {
  await withSofia(page);
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  const search = picker.getByPlaceholder("Search emoji");
  await search.fill("red heart");
  await expect(picker.getByRole("button", { name: "red heart", exact: true })).toBeVisible();
  await search.fill("zzzz");
  await expect(picker).toContainText("No emoji found");
  await search.fill("");
  await expect(picker.getByRole("button", { name: "Animals & Nature" })).toBeVisible();
  await search.fill("red heart");
  await picker.getByRole("button", { name: "red heart", exact: true }).click();
  await page.keyboard.press("Escape");

  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const recent = page.getByRole("dialog", { name: "Emoji" }).getByRole("group", { name: "Recently used" });
  await expect(recent.getByRole("button").first()).toHaveAccessibleName("red heart");
});

test("tone_applies_to_sequences", async ({ page }) => {
  await withSofia(page);
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await picker.getByRole("button", { name: "Skin tone 3" }).click();
  await picker.getByPlaceholder("Search emoji").fill("waving hand");
  await picker.getByRole("button", { name: "waving hand", exact: true }).click();
  const box = page.getByPlaceholder(/Message Sofía/);
  await expect(box).toHaveValue("👋🏽");
  // Every person in a sequence takes the tone; a trailing FE0F goes; no-tone emoji stay.
  for (const [name, want] of [
    ["people holding hands", "🧑🏽‍🤝‍🧑🏽"],
    ["victory hand", "✌🏽"],
    ["man running", "🏃🏽‍♂️"],
    ["grinning face", "😀"],
  ]) {
    await box.fill("");
    await picker.getByPlaceholder("Search emoji").fill(name);
    await picker.getByRole("button", { name, exact: true }).click();
    await expect(box).toHaveValue(want);
  }
  // The tone is remembered.
  await page.keyboard.press("Escape");
  await page.reload();
  await page.getByRole("button", { name: /Sofía/ }).click();
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  await expect(page.getByRole("dialog", { name: "Emoji" }).getByRole("button", { name: "Skin tone 3" })).toHaveAttribute("aria-pressed", "true");
});

test("unsupported_versions_hidden", async ({ page }) => {
  await page.addInitScript(() => ((window as any).__EMOJI_MAX_VERSION__ = 13));
  await withSofia(page);
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await picker.getByPlaceholder("Search emoji").fill("melting face");
  await expect(picker).toContainText("No emoji found");
  // A device that draws newer emoji shows them.
  await page.evaluate(() => ((window as any).__EMOJI_MAX_VERSION__ = 99));
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const again = page.getByRole("dialog", { name: "Emoji" });
  await again.getByPlaceholder("Search emoji").fill("melting face");
  await expect(again.getByRole("button", { name: "melting face", exact: true })).toBeVisible();
});

test("react_with_any_emoji", async ({ page }) => {
  await withSofia(page);
  await page.evaluate((k) => (window as any).__mock.receive(k, "dinner at 8?"), SOFIA_KEY);
  const theirs = page.locator(".msg", { hasText: "dinner at 8?" });
  await theirs.hover();
  await theirs.getByTitle("Add reaction").click();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await picker.getByPlaceholder("Search emoji").fill("pizza");
  await picker.getByRole("button", { name: "pizza", exact: true }).click();
  await expect(picker).toBeHidden();
  await expect(theirs.locator(".react")).toHaveText("🍕 1");
  const [r] = await calls(page, "react");
  expect(r.args).toMatchObject({ emoji: "🍕", on: true });
  // The message box didn't get it.
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("");

  // From the message menu too.
  await theirs.click({ button: "right" });
  await page.getByRole("menu").getByRole("button", { name: "More reactions" }).click();
  await expect(page.getByRole("menu")).toBeHidden();
  await picker.getByPlaceholder("Search emoji").fill("taco");
  await picker.getByRole("button", { name: "taco", exact: true }).click();
  await expect(theirs.locator(".react")).toHaveText(["🍕 1", "🌮 1"]);
  // A reaction too long for the partner's app in its toned form (a kiss with two
  // skin tones) is offered plain instead.
  await theirs.hover();
  await theirs.getByTitle("Add reaction").click();
  await picker.getByRole("button", { name: "Skin tone 5" }).click();
  await picker.getByPlaceholder("Search emoji").fill("kiss woman man");
  await expect(picker.getByRole("button", { name: "kiss woman, man", exact: true })).toHaveText("👩‍❤️‍💋‍👨");
});

test("tone_only_where_drawable", async ({ page }) => {
  // 👯 is old, its toned form is Emoji 17.0: a device without it gets the plain one.
  await page.addInitScript(() => ((window as any).__EMOJI_MAX_VERSION__ = 16));
  await withSofia(page);
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await picker.getByRole("button", { name: "Skin tone 3" }).click();
  await picker.getByPlaceholder("Search emoji").fill("people with bunny ears");
  await expect(picker.getByRole("button", { name: "people with bunny ears", exact: true })).toHaveText("👯");
  await page.evaluate(() => ((window as any).__EMOJI_MAX_VERSION__ = 99));
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  await picker.getByPlaceholder("Search emoji").fill("people with bunny ears");
  await expect(picker.getByRole("button", { name: "people with bunny ears", exact: true })).toHaveText("👯🏽");
});

test("emoji_button_toggles_picker", async ({ page }) => {
  await withSofia(page);
  const btn = page.getByRole("button", { name: "Emoji", exact: true });
  await btn.click();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await expect(picker).toBeVisible();
  await btn.click();
  await expect(picker).toBeHidden();
});

test("picker_survives_bad_recents", async ({ page }) => {
  await page.addInitScript(() => localStorage.setItem("yakluu.emoji.recent", JSON.stringify(["😀", "😀", 5, null, "nope"])));
  await withSofia(page);
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const recent = page.getByRole("dialog", { name: "Emoji" }).getByRole("group", { name: "Recently used" });
  await expect(recent.getByRole("button")).toHaveCount(1);
});

test("picker_that_cant_load_says_so", async ({ page }) => {
  await page.route(/EmojiPicker-.*\.js$/, (r) => r.abort());
  await withSofia(page);
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("Couldn't open the emoji picker");
  // Nothing is left half-open: typing still goes to the message box.
  await page.locator("body").press("h");
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("h");
});

// ---- Attachments --------------------------------------------------------------

function pngBytes(w = 4, h = 3): Buffer {
  const p = new PNG({ width: w, height: h });
  p.data.fill(200);
  return PNG.sync.write(p);
}

const att = (id: string, kind: "image" | "video" | "file", extra: Record<string, unknown> = {}) => ({
  id,
  name: kind === "image" ? `p${id}.jpg` : kind === "video" ? "clip.mp4" : "report.pdf",
  mime: kind === "image" ? "image/jpeg" : kind === "video" ? "video/mp4" : "application/pdf",
  size: 1234,
  kind,
  state: "done",
  has_thumb: kind !== "file",
  width: 4,
  height: 3,
  duration_ms: null,
  ...extra,
});

let mediaTs = Date.now() - 60_000;
const mediaMsg = (id: string, attachments: unknown[], body = "") => ({
  id, contact: SOFIA_KEY, from_me: false, ts: mediaTs++, body, reply_to: null, edited: false,
  pinned: false, status: "received", reactions: [], attachments,
});

/** Sofía's chat, with attachments served from a test address instead of the app's scheme. */
async function withMedia(page: Page, cfg: Record<string, unknown> = {}) {
  await page.route("**/__media/**", (route) => route.fulfill({ contentType: "image/png", body: pngBytes() }));
  await page.addInitScript(() => ((window as any).__YAKLUU_MEDIA_BASE__ = "/__media/"));
  await open(page, { first_run: false, contacts: [sofia()], ...cfg });
  await page.getByRole("button", { name: /Sofía/ }).click();
}

test("attach_shows_chips_and_sends", async ({ page }) => {
  await withMedia(page, {
    pick: ["/home/u/a.png", "/home/u/b.pdf"],
    files: { "/home/u/a.png": { size: 2000, mime: "image/png" }, "/home/u/b.pdf": { size: 3000, mime: "application/pdf" } },
  });
  await page.getByRole("button", { name: "Attach files" }).click();
  const chips = page.getByRole("list", { name: "Files to send" });
  await expect(chips).toContainText("a.png");
  await expect(chips).toContainText("b.pdf");
  await shot(page, "attach_chips");
  // A caption is optional; with one, it goes along.
  await page.getByPlaceholder(/Message Sofía/).fill("look");
  await page.getByRole("button", { name: "Send" }).click();
  let sent = await calls(page, "send");
  expect(sent.at(-1).args.body).toBe("look");
  expect(sent.at(-1).args.attachments).toHaveLength(2);
  await expect(chips).toBeHidden();
  await expect(page.locator(".msg").last()).toContainText("b.pdf");
  // Without a caption, and after taking one file back out.
  await page.getByRole("button", { name: "Attach files" }).click();
  await page.getByRole("button", { name: "Remove a.png" }).click();
  expect(await calls(page, "discard_staged")).toHaveLength(1);
  await expect(page.getByRole("button", { name: "Send" })).toBeEnabled();
  await page.getByRole("button", { name: "Send" }).click();
  sent = await calls(page, "send");
  expect(sent.at(-1).args.body).toBe("");
  expect(sent.at(-1).args.attachments).toHaveLength(1);
});

test("attach_limits_refused", async ({ page }) => {
  const many = Array.from({ length: 11 }, (_, i) => `/home/u/f${i}.png`);
  await withMedia(page, { pick: many });
  await page.getByRole("button", { name: "Attach files" }).click();
  await expect(page.getByRole("alert")).toHaveText("You can send at most 10 files at once.");
  expect(await calls(page, "attach_paths")).toHaveLength(0);
  await expect(page.getByRole("list", { name: "Files to send" })).toBeHidden();
  await page.evaluate(() => {
    const m = (window as any).__mock;
    m.setPick(["/home/u/big.mov"]);
    m.setFile("/home/u/big.mov", { size: 101 * 1024 * 1024, mime: "video/quicktime" });
  });
  await page.getByRole("button", { name: "Attach files" }).click();
  await expect(page.getByRole("alert")).toHaveText("“big.mov” is bigger than 100 MB.");
  await expect(page.getByRole("list", { name: "Files to send" })).toBeHidden();
});

test("photo_opens_viewer_and_steps", async ({ page }) => {
  await withMedia(page, {
    messages: { [SOFIA_KEY]: [mediaMsg("m1", [att("1", "image"), att("2", "image")]), mediaMsg("m2", [att("3", "image")], "sunset"),
      mediaMsg("m3", [att("4", "file", { state: "fetching" })])] },
  });
  await page.evaluate((k) => (window as any).__mock.progress(k, "m3", "4", 30, 100), SOFIA_KEY);
  await shot(page, "media_in_chat");
  await page.getByRole("button", { name: "Open photo p1.jpg" }).click();
  const viewer = page.getByRole("dialog", { name: "Photo viewer" });
  await expect(viewer).toContainText("p1.jpg");
  await expect(viewer).toContainText("1 of 3");
  await shot(page, "photo_viewer");
  await page.keyboard.press("ArrowRight");
  await expect(viewer).toContainText("2 of 3");
  await page.keyboard.press("ArrowRight");
  await expect(viewer).toContainText("p3.jpg");
  await page.keyboard.press("ArrowRight");
  await expect(viewer).toContainText("3 of 3");
  await page.keyboard.press("ArrowLeft");
  await expect(viewer).toContainText("2 of 3");
  await viewer.getByRole("button", { name: "Save" }).click();
  expect((await calls(page, "save_attachment")).at(-1).args).toEqual({ msg: "m1", att: "2" });
  await page.keyboard.press("Escape");
  await expect(viewer).toBeHidden();
});

test("video_plays_inline_or_card", async ({ page }) => {
  await withMedia(page, { messages: { [SOFIA_KEY]: [mediaMsg("m1", [att("v", "video")])] } });
  // The test server's bytes aren't a playable video: it becomes a file card with Save.
  const card = page.locator(".msg").getByRole("group", { name: "clip.mp4" });
  await expect(card).toContainText("Can't play this video here");
  await card.getByRole("button", { name: "Save" }).click();
  expect((await calls(page, "save_attachment")).at(-1).args).toEqual({ msg: "m1", att: "v" });
  // Right-click on an attachment offers "Save as…" in the message menu.
  await card.click({ button: "right" });
  await page.getByRole("menuitem", { name: /Save as/ }).click();
  expect(await calls(page, "save_attachment")).toHaveLength(2);
});

test("progress_and_retry", async ({ page }) => {
  await withMedia(page, {
    messages: { [SOFIA_KEY]: [mediaMsg("m1", [att("1", "image", { state: "fetching" })])] },
  });
  await page.evaluate((k) => (window as any).__mock.progress(k, "m1", "1", 50, 100), SOFIA_KEY);
  const bar = page.getByRole("progressbar", { name: "Receiving p1.jpg" });
  await expect(bar).toHaveAttribute("aria-valuenow", "50");
  await expect(page.locator(".msg")).toContainText("50%");
  await page.evaluate(() => (window as any).__mock.update("m1", {
    attachments: [{ id: "1", name: "p1.jpg", mime: "image/jpeg", size: 1234, kind: "image", state: "failed",
      has_thumb: true, width: 4, height: 3, duration_ms: null }],
  }));
  await expect(page.locator(".msg")).toContainText("Couldn't receive this file.");
  await expect(bar).toBeHidden();
  await page.getByRole("button", { name: "Retry" }).click();
  expect((await calls(page, "retry_attachment")).at(-1).args).toEqual({ msg: "m1", att: "1" });
});

test("preview_text_for_media", async ({ page }) => {
  await withMedia(page, { messages: { [SOFIA_KEY]: [mediaMsg("m1", [att("1", "image")])] } });
  const row = page.getByRole("button", { name: /Sofía/ });
  await expect(row).toContainText("📷 Photo");
  await page.evaluate((k) => (window as any).__mock.receiveMedia(k, [
    { id: "9", name: "report.pdf", mime: "application/pdf", size: 10, kind: "file", state: "fetching", has_thumb: false,
      width: null, height: null, duration_ms: null },
    { id: "8", name: "c.mp4", mime: "video/mp4", size: 10, kind: "video", state: "fetching", has_thumb: false,
      width: null, height: null, duration_ms: null },
  ]), SOFIA_KEY);
  await expect(row).toContainText("📎 report.pdf +1");
});

test("paste_image_stages_it", async ({ page }) => {
  await withMedia(page);
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.focus();
  await page.evaluate((b64) => {
    const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    const dt = new DataTransfer();
    dt.items.add(new File([bytes], "image.png", { type: "image/png" }));
    document.querySelector("textarea")!.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  }, pngBytes(10, 10).toString("base64"));
  await expect(page.getByRole("list", { name: "Files to send" })).toContainText("image.png");
  expect(await calls(page, "upload_begin")).toHaveLength(1);
  expect(await calls(page, "upload_finish")).toHaveLength(1);
  await page.getByRole("button", { name: "Send" }).click();
  expect((await calls(page, "send")).at(-1).args.attachments).toHaveLength(1);
});

/** A short real video, recorded in the page (base64 WebM). */
test("desktop_video_gets_poster_frame", async ({ page }) => {
  // Like the real app, attachments come from another origin than the page.
  let video = Buffer.alloc(0);
  await page.route("http://media.test/**", (route) =>
    route.fulfill({ contentType: "video/webm", body: video, headers: { "Access-Control-Allow-Origin": "http://localhost:4173" } }));
  await page.addInitScript(() => ((window as any).__YAKLUU_MEDIA_BASE__ = "http://media.test/"));
  await open(page, {
    first_run: false, contacts: [sofia()],
    pick: ["/home/u/clip.webm"], files: { "/home/u/clip.webm": { size: 5000, mime: "video/webm" } },
  });
  await page.getByRole("button", { name: /Sofía/ }).click();
  const b64 = await recordWebm(page);
  video = Buffer.from(b64, "base64");
  await page.getByRole("button", { name: "Attach files" }).click();
  await expect.poll(async () => (await calls(page, "set_poster")).length, { timeout: 10_000 }).toBe(1);
  const poster = (await calls(page, "set_poster"))[0].args;
  expect(poster.width).toBe(64);
  expect(atob(poster.thumbB64).slice(0, 2)).toBe("\xff\xd8");
});

test("upload_finishing_after_chat_closes_is_dropped", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), pablo()], delay: { upload_chunk: 400 } });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await page.evaluate(() => {
    const dt = new DataTransfer();
    dt.items.add(new File([new Uint8Array(1000)], "notes.bin"));
    document.querySelector("textarea")!.dispatchEvent(new ClipboardEvent("paste", { clipboardData: dt, bubbles: true, cancelable: true }));
  });
  await expect(page.getByRole("list", { name: "Files to send" })).toContainText("Adding");
  // Off to another chat while it's still on its way.
  await page.getByRole("button", { name: /Pablo/ }).click();
  await expect.poll(async () => (await calls(page, "upload_finish")).length).toBe(1);
  await expect.poll(async () => (await calls(page, "discard_staged")).length).toBe(1);
});

test("video_keeps_playing_when_its_message_changes", async ({ page }) => {
  let video = Buffer.alloc(0);
  await page.route("http://media.test/**", (route) =>
    route.fulfill({ contentType: "video/webm", body: video, headers: { "Access-Control-Allow-Origin": "http://localhost:4173" } }));
  await page.addInitScript(() => ((window as any).__YAKLUU_MEDIA_BASE__ = "http://media.test/"));
  await open(page, { first_run: false, contacts: [sofia()] });
  video = Buffer.from(await recordWebm(page), "base64");
  await page.evaluate((k) => (window as any).__mock.receiveMedia(k, [{
    id: "v", name: "clip.webm", mime: "video/webm", size: 5000, kind: "video", state: "done", has_thumb: false,
    width: 64, height: 48, duration_ms: 800 }]), SOFIA_KEY);
  await page.getByRole("button", { name: /Sofía/ }).click();
  const el = page.locator(".msg video");
  await expect.poll(() => el.evaluate((v: HTMLVideoElement) => v.readyState)).toBeGreaterThan(0);
  await el.evaluate((v) => ((v as any).__mark = true));
  // She reacts to it: the same player stays.
  const id = await page.evaluate(() => (window as any).__mock.calls.length && document.querySelector(".msg")!.getAttribute("data-id"));
  await page.evaluate((id) => (window as any).__mock.update(id, { reactions: [{ emoji: "👍", mine: false }] }), id);
  await expect(page.locator(".msg")).toContainText("👍");
  await page.waitForTimeout(100);
  expect(await el.evaluate((v) => (v as any).__mark === true)).toBe(true);
});

// ---- Updates -----------------------------------------------------------------

async function openUpdates(page: Page, cfg: Record<string, unknown> = {}) {
  await open(page, { first_run: false, contacts: [sofia()], ...cfg });
  await page.getByRole("button", { name: "Settings" }).click();
  return page.getByRole("dialog", { name: "Settings" }).getByRole("group", { name: "Updates" });
}

test("update_up_to_date", async ({ page }) => {
  const box = await openUpdates(page, { update: null });
  await expect(box).toContainText("YaKluu 0.1.0");
  // Nothing checks until asked.
  expect(await calls(page, "check_update")).toHaveLength(0);
  await box.getByRole("button", { name: "Check for updates" }).click();
  await expect(box).toContainText("You have the latest version.");
  expect(await calls(page, "check_update")).toHaveLength(1);
});

test("update_installs_once", async ({ page }) => {
  const box = await openUpdates(page, { update: { version: "0.2.0" }, delay: { install_update: 600 } });
  await box.getByRole("button", { name: "Check for updates" }).click();
  await expect(box).toContainText("Version 0.2.0 is ready.");
  const go = box.getByRole("button", { name: "Update and restart" });
  await go.dblclick({ force: true });
  await expect(box.getByRole("progressbar", { name: "Downloading update" })).toBeVisible();
  await expect(box).toContainText("Downloading… 50%");
  await page.waitForTimeout(800);
  expect(await calls(page, "install_update")).toHaveLength(1);
});

test("update_check_while_release_is_being_prepared", async ({ page }) => {
  const box = await openUpdates(page, { update: "preparing" });
  await box.getByRole("button", { name: "Check for updates" }).click();
  const hint = box.locator(".hint", { hasText: "An update is being prepared. Try again in a few minutes." });
  await expect(hint).toBeVisible();
  await expect(box.locator(".error")).toHaveCount(0);
  await expect(box.getByRole("button", { name: "Check for updates" })).toBeEnabled();
});

test("update_check_fails_then_retries", async ({ page }) => {
  const box = await openUpdates(page, { update: "error" });
  const check = box.getByRole("button", { name: "Check for updates" });
  await check.click();
  await expect(box).toContainText("Couldn't check for updates. Check your internet and try again.");
  await page.evaluate(() => (window as any).__mock.setUpdate(null));
  await check.click();
  await expect(box).toContainText("You have the latest version.");
});

test("update_install_error_shows_copy", async ({ page }) => {
  const box = await openUpdates(page, { update: { version: "0.2.0" }, installError: true });
  await box.getByRole("button", { name: "Check for updates" }).click();
  await box.getByRole("button", { name: "Update and restart" }).click();
  await expect(box).toContainText("The update couldn't be installed. Try again later.");
  await expect(box.getByRole("button", { name: "Update and restart" })).toBeEnabled();
});

test("update_keeps_going_when_settings_reopens", async ({ page }) => {
  const box = await openUpdates(page, { update: { version: "0.2.0" }, installMs: 3000 });
  await box.getByRole("button", { name: "Check for updates" }).click();
  await box.getByRole("button", { name: "Update and restart" }).click();
  await expect(box.getByRole("progressbar", { name: "Downloading update" })).toBeVisible();
  await page.getByRole("dialog", { name: "Settings" }).getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog", { name: "Settings" })).toHaveCount(0);
  await page.getByRole("button", { name: "Settings" }).click();
  const again = page.getByRole("dialog", { name: "Settings" }).getByRole("group", { name: "Updates" });
  // Still downloading: no way to start a second one.
  await expect(again.getByRole("progressbar", { name: "Downloading update" })).toBeVisible();
  await expect(again.getByRole("button", { name: "Check for updates" })).toHaveCount(0);
  await expect(again.getByRole("button", { name: "Update and restart" })).toBeDisabled();
  expect(await calls(page, "install_update")).toHaveLength(1);
});

// Settings → Voice. Chromium's fake microphone plays beeps.
async function openVoice(page: Page, cfg: Record<string, unknown> = {}, setup?: () => void) {
  await page.addInitScript(() => ((window as any).__VOICE_TEST_MS__ = 400));
  if (setup) await page.addInitScript(setup);
  await open(page, { first_run: false, contacts: [sofia()], ...cfg });
  await page.getByRole("button", { name: "Settings" }).click();
  return page.getByRole("dialog", { name: "Settings" }).getByRole("group", { name: "Voice" });
}

test("voice_mic_test_shows_level", async ({ page }) => {
  const box = await openVoice(page);
  await box.getByRole("button", { name: "Start mic test" }).click();
  const meter = box.getByRole("meter", { name: "Mic level" });
  await expect
    .poll(async () => Number(await meter.getAttribute("aria-valuenow")), { timeout: 5000 })
    .toBeGreaterThan(0);
  await expect(box.getByRole("button", { name: "Stop mic test" })).toBeVisible();
});

test("voice_record_plays_back_through_opus", async ({ page }) => {
  const box = await openVoice(page);
  await box.getByRole("button", { name: "Record and play back" }).click();
  await expect(box).toContainText("Done. That's how the other person will hear you.", { timeout: 5000 });
  const sent = await calls(page, "voice_loopback");
  expect(sent).toHaveLength(1);
  const bytes = await page.evaluate(() => (window as any).__mock.loopbackBytes);
  expect(bytes).toEqual([expect.any(Number)]);
  expect(bytes[0]).toBeGreaterThan(0);
  expect(bytes[0] % 1920).toBe(0);
});

test("voice_echo_check_runs", async ({ page }) => {
  const box = await openVoice(page);
  await expect(box).toContainText("Use your speakers, not headphones.");
  await box.getByRole("button", { name: "Echo check" }).click();
  await expect(box).toContainText("If you heard the beeps in the playback, echo cancelling isn't working", {
    timeout: 5000,
  });
  expect(await calls(page, "voice_loopback")).toHaveLength(0);
});

test("voice_picks_and_saves_microphone", async ({ page }) => {
  const box = await openVoice(page);
  await box.getByRole("button", { name: "Start mic test" }).click();
  const mic = box.getByRole("combobox", { name: "Microphone" });
  await expect.poll(async () => (await mic.locator("option").count())).toBeGreaterThan(1);
  const id = await mic.locator("option").nth(1).getAttribute("value");
  await mic.selectOption({ index: 1 });
  await expect.poll(async () => (await calls(page, "set_voice_settings")).map((c: any) => c.args.settings.mic)).toContain(id);
});

test("voice_missing_mic_falls_back", async ({ page }) => {
  const box = await openVoice(page, { voice: { mode: "open", ptt_key: null, mic: "gone", speaker: null } });
  await box.getByRole("button", { name: "Start mic test" }).click();
  await expect(box).toContainText("Your chosen microphone isn't connected, so the default one is used.");
  const meter = box.getByRole("meter", { name: "Mic level" });
  await expect
    .poll(async () => Number(await meter.getAttribute("aria-valuenow")), { timeout: 5000 })
    .toBeGreaterThan(0);
});

test("voice_mic_denied_explains", async ({ page }) => {
  const box = await openVoice(page, {}, () => {
    navigator.mediaDevices.getUserMedia = () => Promise.reject(new DOMException("denied", "NotAllowedError"));
  });
  await box.getByRole("button", { name: "Start mic test" }).click();
  await expect(box).toContainText("In System Settings → Privacy & Security → Microphone, switch YaKluu on.");
  await expect(box).toContainText("switch it off and on again");
  await box.getByRole("button", { name: "Open settings" }).click();
  expect((await calls(page, "open_privacy")).map((c: any) => c.args)).toEqual([{ kind: "microphone" }]);
});

test("voice_mic_denied_on_windows", async ({ page }) => {
  const box = await openVoice(page, { os: "windows" }, () => {
    navigator.mediaDevices.getUserMedia = () => Promise.reject(new DOMException("denied", "NotAllowedError"));
  });
  await box.getByRole("button", { name: "Start mic test" }).click();
  await expect(box).toContainText("Let desktop apps access your microphone");
});

test("voice_no_mic_explains", async ({ page }) => {
  const box = await openVoice(page, {}, () => {
    navigator.mediaDevices.getUserMedia = () => Promise.reject(new DOMException("none", "NotFoundError"));
  });
  await box.getByRole("button", { name: "Start mic test" }).click();
  await expect(box).toContainText("No microphone found. Plug one in, then try again.");
});

test("voice_speaker_line_without_setSinkId", async ({ page }) => {
  const box = await openVoice(page, {}, () => {
    delete (AudioContext.prototype as any).setSinkId;
  });
  await expect(box).toContainText("Uses your computer's default speaker.");
  await expect(box.getByRole("combobox", { name: "Speaker" })).toHaveCount(0);
});

test("voice_closing_settings_releases_mic", async ({ page }) => {
  const box = await openVoice(page, {}, () => {
    const real = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
    (window as any).__tracks = [];
    navigator.mediaDevices.getUserMedia = async (c) => {
      const s = await real(c);
      (window as any).__tracks.push(...s.getTracks());
      return s;
    };
  });
  await box.getByRole("button", { name: "Start mic test" }).click();
  await expect(box.getByRole("button", { name: "Stop mic test" })).toBeVisible();
  await page.getByRole("dialog", { name: "Settings" }).getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog", { name: "Settings" })).toHaveCount(0);
  const states = await page.evaluate(() => (window as any).__tracks.map((t: MediaStreamTrack) => t.readyState));
  expect(states.length).toBeGreaterThan(0);
  expect(states.every((s: string) => s === "ended")).toBe(true);
});

// Settings → Voice → push-to-talk.
const pttVoice = (key: string | null = null) => ({ voice: { mode: key ? "ptt" : "open", ptt_key: key, mic: null, speaker: null } });
const savedVoice = async (page: Page) => (await calls(page, "set_voice_settings")).map((c: any) => c.args.settings);
const auxButton = (page: Page, button: number) =>
  page.evaluate((b) => {
    const opts = { button: b, bubbles: true, cancelable: true };
    const down = new MouseEvent("mousedown", opts);
    const up = new MouseEvent("mouseup", opts);
    document.body.dispatchEvent(down);
    document.body.dispatchEvent(up);
    return [down.defaultPrevented, up.defaultPrevented];
  }, button);

test("voice_ptt_records_a_key", async ({ page }) => {
  const box = await openVoice(page);
  await box.getByRole("radio", { name: "Push-to-talk" }).check();
  await box.getByRole("button", { name: "Change" }).click();
  await expect(box).toContainText("Press a key or mouse button… (Esc to cancel)");
  await page.keyboard.press("v");
  await expect(box).toContainText("Push-to-talk key: V");
  expect((await savedVoice(page)).at(-1)).toMatchObject({ mode: "ptt", ptt_key: "KeyV" });
  await expect.poll(async () => (await calls(page, "ptt_start")).map((c: any) => c.args)).toContainEqual({ key: "KeyV" });
});

test("voice_ptt_records_mouse_back", async ({ page }) => {
  const box = await openVoice(page, pttVoice("KeyV"));
  await box.getByRole("button", { name: "Change" }).click();
  expect(await auxButton(page, 3)).toEqual([true, true]); // Back doesn't navigate the app.
  await expect(box).toContainText("Push-to-talk key: Mouse back button");
  expect((await savedVoice(page)).at(-1)).toMatchObject({ ptt_key: "MouseBack" });
});

test("voice_ptt_escape_cancels", async ({ page }) => {
  const box = await openVoice(page, pttVoice("KeyV"));
  await box.getByRole("button", { name: "Change" }).click();
  await page.keyboard.press("Escape");
  await expect(box).toContainText("Push-to-talk key: V");
  await expect(box).not.toContainText("Press a key or mouse button");
  await expect(page.getByRole("dialog", { name: "Settings" })).toBeVisible(); // Esc didn't close Settings.
  expect(await savedVoice(page)).toHaveLength(0);
});

test("voice_ptt_refuses_caps_lock", async ({ page }) => {
  const box = await openVoice(page, pttVoice("KeyV"));
  await box.getByRole("button", { name: "Change" }).click();
  await page.keyboard.press("CapsLock");
  await expect(box).toContainText("Caps Lock can't be used. Pick another key.");
  await expect(box).toContainText("Press a key or mouse button…");
  await page.keyboard.press("b");
  await expect(box).toContainText("Push-to-talk key: B");
  expect((await savedVoice(page)).map((s: any) => s.ptt_key)).toEqual(["KeyB"]);
});

test("voice_ptt_ignores_plain_clicks", async ({ page }) => {
  const box = await openVoice(page, pttVoice("KeyV"));
  await box.getByRole("button", { name: "Change" }).click();
  const prompt = box.getByText("Press a key or mouse button…");
  await prompt.click();
  await prompt.click({ button: "right" });
  await expect(box).toContainText("Press a key or mouse button…");
  await box.getByRole("button", { name: "Cancel" }).click();
  await expect(box).toContainText("Push-to-talk key: V");
  expect(await savedVoice(page)).toHaveLength(0);
});

test("voice_ptt_light_follows_key", async ({ page }) => {
  const box = await openVoice(page, pttVoice("KeyV"));
  await expect(box).toContainText("Hold your key to try it — works while other apps are in front.");
  const light = box.getByLabel("Push-to-talk held");
  await expect(light).toHaveAttribute("data-on", "false");
  await page.evaluate(() => (window as any).__mock.pttState(true));
  await expect(light).toHaveAttribute("data-on", "true");
  await page.evaluate(() => (window as any).__mock.pttState(false));
  await expect(light).toHaveAttribute("data-on", "false");
});

test("voice_ptt_needs_permission", async ({ page }) => {
  const box = await openVoice(page, { ...pttVoice("KeyV"), ptt: "needs_permission" });
  await expect(box).toContainText("Push-to-talk needs the Input Monitoring permission");
  await expect(box).toContainText("If it's already on, switch it off and on again — macOS forgets after an update.");
  await box.getByRole("button", { name: "Open Input Monitoring settings" }).click();
  expect((await calls(page, "open_privacy")).map((c: any) => c.args)).toEqual([{ kind: "input_monitoring" }]);
  await page.evaluate(() => (window as any).__mock.setPtt("listening"));
  await box.getByRole("button", { name: "Check again" }).click();
  await expect(box).toContainText("Hold your key to try it");
});

test("voice_ptt_unsupported", async ({ page }) => {
  const box = await openVoice(page, { ...pttVoice("KeyV"), ptt: "unsupported", os: "linux" });
  await expect(box).toContainText("Push-to-talk isn't available on this computer.");
});

test("voice_ptt_stops_on_close_and_open_mic", async ({ page }) => {
  const box = await openVoice(page, pttVoice("KeyV"));
  await expect.poll(async () => (await calls(page, "ptt_start")).length).toBe(1);
  await box.getByRole("radio", { name: "Open mic" }).check();
  await expect.poll(async () => (await calls(page, "ptt_stop")).length).toBeGreaterThanOrEqual(1);
  await box.getByRole("radio", { name: "Push-to-talk" }).check();
  await expect.poll(async () => (await calls(page, "ptt_start")).length).toBe(2);
  const before = (await calls(page, "ptt_stop")).length;
  await page.getByRole("dialog", { name: "Settings" }).getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog", { name: "Settings" })).toHaveCount(0);
  expect((await calls(page, "ptt_stop")).length).toBeGreaterThan(before);
});

// Records the tracks getUserMedia hands out (optionally after a delay) as window.__tracks.
const trackTracks = (delayMs = 0) => `(() => {
  const real = navigator.mediaDevices.getUserMedia.bind(navigator.mediaDevices);
  window.__tracks = [];
  window.__opens = 0;
  navigator.mediaDevices.getUserMedia = async (c) => {
    window.__opens++;
    await new Promise((r) => setTimeout(r, ${delayMs}));
    const s = await real(c);
    window.__tracks.push(...s.getTracks());
    return s;
  };
})()`;

test("voice_quick_clicks_open_the_mic_once", async ({ page }) => {
  await page.addInitScript(trackTracks(500));
  const box = await openVoice(page);
  await box.getByRole("button", { name: "Start mic test" }).click();
  await box.getByRole("button", { name: "Record and play back" }).click({ timeout: 300 }).catch(() => {});
  await expect(box.getByRole("button", { name: "Stop mic test" })).toBeVisible();
  await page.waitForTimeout(800);
  await page.getByRole("dialog", { name: "Settings" }).getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog", { name: "Settings" })).toHaveCount(0);
  const states = await page.evaluate(() => (window as any).__tracks.map((t: MediaStreamTrack) => t.readyState));
  expect(states.length).toBeGreaterThan(0);
  expect(states.every((s: string) => s === "ended")).toBe(true);
});

test("voice_devices_locked_while_recording", async ({ page }) => {
  await page.addInitScript(() => ((window as any).__VOICE_TEST_MS__ = 3000));
  const box = await openVoice(page);
  await box.getByRole("button", { name: "Record and play back" }).click();
  await expect(box).toContainText("Recording… speak now");
  await expect(box.getByRole("combobox", { name: "Microphone" })).toBeDisabled();
  await expect(box.getByRole("combobox", { name: "Speaker" })).toBeDisabled();
});

test("voice_unplugged_mic_mid_recording_says_so", async ({ page }) => {
  await page.addInitScript(() => ((window as any).__VOICE_TEST_MS__ = 3000));
  await page.addInitScript(trackTracks());
  const box = await openVoice(page);
  await box.getByRole("button", { name: "Record and play back" }).click();
  await expect(box).toContainText("Recording… speak now");
  await page.evaluate(() => {
    for (const t of (window as any).__tracks as MediaStreamTrack[]) {
      t.stop();
      t.dispatchEvent(new Event("ended"));
    }
  });
  await expect(box).toContainText("The microphone was disconnected.");
  await expect(box).not.toContainText("Recording… speak now");
  await expect(box.getByRole("button", { name: "Record and play back" })).toBeEnabled();
});

// ---- Calls ------------------------------------------------------------------

const tone = (page: Page) => page.evaluate(() => document.documentElement.dataset.tone ?? "");
const callBar = (page: Page) => page.getByRole("region", { name: "Call", exact: true });
const popup = (page: Page) => page.getByRole("dialog", { name: "Incoming call" });

/** Counts frames the page queues for playback (in the page, not the worklet). */
function countFed() {
  (window as any).__fed = 0;
  const post = MessagePort.prototype.postMessage;
  MessagePort.prototype.postMessage = function (this: MessagePort, m: unknown, ...rest: any[]) {
    if (m instanceof Int16Array) (window as any).__fed++;
    return (post as any).call(this, m, ...rest);
  };
}

/** Sofía calls; we answer. */
async function inCall(page: Page, cfg: Record<string, unknown> = {}) {
  await open(page, { first_run: false, contacts: [sofia()], ...cfg });
  await page.getByRole("button", { name: /Sofía/ }).first().click();
  await page.evaluate((k) => (window as any).__mock.ring(k), SOFIA_KEY);
  await popup(page).getByRole("button", { name: "Accept", exact: true }).click();
  await expect(callBar(page)).toBeVisible();
}

test("call_button_disabled_when_offline", async ({ page }) => {
  await withSofia(page, "offline");
  const btn = page.getByRole("button", { name: "Call", exact: true });
  await expect(btn).toBeDisabled();
  await expect(btn).toHaveAttribute("title", "Sofía is offline");
});

test("call_button_says_needs_update", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia()], call_error: "Sofía needs to update YaKluu" });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await page.getByRole("button", { name: "Call", exact: true }).click();
  await expect(page.getByRole("alert")).toContainText("Sofía needs to update YaKluu");
  const btn = page.getByRole("button", { name: "Call", exact: true });
  await expect(btn).toBeDisabled();
  await expect(btn).toHaveAttribute("title", "Sofía needs to update YaKluu");
});

test("outgoing_call_rings_back_and_cancels", async ({ page }) => {
  await withSofia(page);
  await page.getByRole("button", { name: "Call", exact: true }).click();
  await expect(callBar(page)).toContainText("Calling Sofía…");
  await expect.poll(() => tone(page)).toBe("ringback");
  await callBar(page).getByRole("button", { name: "Cancel", exact: true }).click();
  expect(await calls(page, "call_leave")).toHaveLength(1);
  await expect.poll(() => tone(page)).toBe("");
  await expect(page.getByRole("list")).toContainText("📞 Cancelled call");
});

test("outgoing_call_no_answer_says_so", async ({ page }) => {
  await withSofia(page);
  await page.getByRole("button", { name: "Call", exact: true }).click();
  await page.evaluate(() => (window as any).__mock.endCall("no_answer", "no_answer"));
  await expect(callBar(page)).toContainText("No answer");
  await expect(page.getByRole("list")).toContainText("📞 No answer");
  await expect.poll(() => tone(page)).toBe("");
});

test("outgoing_call_busy_says_so", async ({ page }) => {
  await withSofia(page);
  await page.getByRole("button", { name: "Call", exact: true }).click();
  await page.evaluate(() => (window as any).__mock.endCall("busy", null));
  await expect(callBar(page)).toContainText("Sofía is in another call");
});

test("incoming_call_popup_accept_starts_timer", async ({ page }) => {
  await withSofia(page);
  await page.evaluate((k) => (window as any).__mock.ring(k), SOFIA_KEY);
  const dlg = popup(page);
  await expect(dlg).toContainText("Sofía");
  await expect(dlg).toContainText("Incoming call");
  await expect.poll(() => tone(page)).toBe("ring");
  await shot(page, "call_incoming_popup");
  await dlg.getByRole("button", { name: "Accept", exact: true }).click();
  await expect(dlg).toBeHidden();
  await expect.poll(() => tone(page)).toBe("");
  await expect(callBar(page).getByRole("timer")).toHaveText(/^0:0\d$/);
  await shot(page, "call_bar");
});

test("incoming_call_escape_does_not_decline", async ({ page }) => {
  await withSofia(page);
  await page.evaluate((k) => (window as any).__mock.ring(k), SOFIA_KEY);
  await expect(popup(page)).toBeVisible();
  await page.keyboard.press("Escape");
  await page.mouse.click(10, 10);
  await expect(popup(page)).toBeVisible();
  expect(await calls(page, "call_decline")).toHaveLength(0);
  await popup(page).getByRole("button", { name: "Decline", exact: true }).click();
  await expect(popup(page)).toBeHidden();
  expect(await calls(page, "call_decline")).toHaveLength(1);
  await expect(page.getByRole("list")).toContainText("📞 Declined call from Sofía");
});

test("incoming_call_shows_popup_even_when_audio_is_locked", async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(AudioContext.prototype, "state", { get: () => "suspended" });
    AudioContext.prototype.resume = () => Promise.reject(new DOMException("no", "NotAllowedError"));
  });
  await withSofia(page);
  await page.evaluate((k) => (window as any).__mock.ring(k), SOFIA_KEY);
  await expect(popup(page)).toBeVisible();
  await expect(popup(page).getByRole("button", { name: "Accept", exact: true })).toBeEnabled();
});

test("incoming_call_shows_over_settings", async ({ page }) => {
  await withSofia(page);
  await page.getByRole("button", { name: "Settings" }).click();
  await page.evaluate((k) => (window as any).__mock.ring(k), SOFIA_KEY);
  await expect(popup(page)).toBeVisible();
  await popup(page).getByRole("button", { name: "Accept", exact: true }).click();
  await expect(popup(page)).toBeHidden();
});

test("call_mute_deafen_leave", async ({ page }) => {
  await inCall(page);
  const bar = callBar(page);
  await bar.getByRole("button", { name: "Mute", exact: true }).click();
  await expect(bar.getByRole("button", { name: "Unmute", exact: true })).toBeVisible();
  await bar.getByRole("button", { name: "Deafen", exact: true }).click();
  await expect(bar.getByRole("button", { name: "Undeafen", exact: true })).toBeVisible();
  await bar.getByRole("button", { name: "Undeafen", exact: true }).click();
  // Muted before deafening: still muted.
  await expect(bar.getByRole("button", { name: "Unmute", exact: true })).toBeVisible();
  expect((await calls(page, "call_mute")).map((c: any) => c.args.on)).toEqual([true]);
  expect((await calls(page, "call_deafen")).map((c: any) => c.args.on)).toEqual([true, false]);
  await bar.getByRole("button", { name: "Leave", exact: true }).click();
  await expect(bar).toBeHidden();
  await expect(page.getByRole("list")).toContainText(/📞 Call · 1 min/);
});

test("call_shows_peer_talking_and_mute", async ({ page }) => {
  await inCall(page);
  await page.evaluate(() => (window as any).__mock.callEvent({ peer_talking: true, peer_muted: true, peer_deafened: true }));
  const bar = callBar(page);
  await expect(bar.locator(".talking")).toHaveCount(1);
  await expect(bar.getByLabel("Sofía is muted")).toBeVisible();
  await expect(bar.getByLabel("Sofía is deafened")).toBeVisible();
  await page.evaluate(() => (window as any).__mock.callEvent({ peer_talking: false }));
  await expect(bar.locator(".talking")).toHaveCount(0);
});

test("call_reconnecting_then_lost", async ({ page }) => {
  await inCall(page);
  await page.evaluate(() => (window as any).__mock.callEvent({ phase: "reconnecting" }));
  await expect(callBar(page)).toContainText("Reconnecting…");
  await page.evaluate(() => (window as any).__mock.endCall("lost", "call", 90));
  await expect(callBar(page)).toContainText("Call lost");
  await expect(page.getByRole("list")).toContainText("📞 Call · 2 min");
});

test("call_keeps_going_across_chats", async ({ page }) => {
  await inCall(page, { contacts: [sofia(), pablo()] });
  await page.getByRole("button", { name: /Pablo/ }).click();
  await expect(callBar(page)).toBeHidden();
  const row = page.getByRole("button", { name: /Sofía/ });
  await expect(row.getByLabel("In a call")).toBeVisible();
  expect(await calls(page, "call_leave")).toHaveLength(0);
  await row.click();
  await expect(callBar(page)).toBeVisible();
});

test("call_streams_mic_and_plays_what_comes_back", async ({ page }) => {
  await page.addInitScript(countFed);
  await inCall(page);
  await expect.poll(async () => (await page.evaluate(() => (window as any).__mock.callAudioBytes)).length).toBeGreaterThan(2);
  const sizes: number[] = await page.evaluate(() => (window as any).__mock.callAudioBytes);
  expect(new Set(sizes)).toEqual(new Set([3840]));
  const before = await page.evaluate(() => (window as any).__fed);
  await page.evaluate(() => (window as any).__mock.pushCallPcm(5));
  await expect.poll(() => page.evaluate(() => (window as any).__fed)).toBeGreaterThanOrEqual(before + 5);
  await callBar(page).getByRole("button", { name: "Leave", exact: true }).click();
  const n = (await page.evaluate(() => (window as any).__mock.callAudioBytes)).length;
  await page.waitForTimeout(300);
  expect((await page.evaluate(() => (window as any).__mock.callAudioBytes)).length).toBeLessThanOrEqual(n + 1);
});

test("call_bar_shows_mic_problem_and_keeps_the_call", async ({ page }) => {
  await page.addInitScript(() => {
    navigator.mediaDevices.getUserMedia = () => Promise.reject(new DOMException("denied", "NotAllowedError"));
  });
  await inCall(page);
  await expect(callBar(page)).toContainText("isn't allowed to use the microphone");
  expect(await calls(page, "call_leave")).toHaveLength(0);
});

test("call_bar_says_when_sound_cant_start", async ({ page }) => {
  await page.addInitScript(() => {
    Object.defineProperty(AudioContext.prototype, "state", { get: () => "suspended" });
    AudioContext.prototype.resume = () => Promise.reject(new DOMException("no", "NotAllowedError"));
  });
  await inCall(page, { call: { path: "unknown" } });
  const bar = callBar(page);
  await expect(bar).toContainText("The computer didn't start the sound system. Leave the call and call again.");
  await expect(bar).not.toContainText("Settings");
  // No connection badge until the path is known.
  await expect(bar.locator(".badge")).toHaveCount(0);
  expect(await calls(page, "call_leave")).toHaveLength(0);
});

test("call_bar_explains_push_to_talk_problem", async ({ page }) => {
  await inCall(page);
  await page.evaluate(() => (window as any).__mock.emit("call-ptt-problem", null));
  await expect(callBar(page)).toContainText("Push-to-talk isn't working");
});

test("call_lines_render_in_order", async ({ page }) => {
  const t = new Date(2026, 11, 18, 21, 41).getTime();
  const msg = (id: string, ts: number, body: string) => ({
    id, contact: SOFIA_KEY, from_me: false, ts, body, reply_to: null, edited: false, pinned: false,
    status: "received", reactions: [], attachments: [],
  });
  await open(page, {
    first_run: false,
    contacts: [sofia()],
    messages: { [SOFIA_KEY]: [msg("01", t - 60_000, "before"), msg("02", t + 60_000, "after")] },
    call_lines: {
      [SOFIA_KEY]: [
        { id: "c1", contact: SOFIA_KEY, ts: t, kind: "missed", secs: 0 },
        { id: "c2", contact: SOFIA_KEY, ts: t + 120_000, kind: "call", secs: 1380 },
      ],
    },
  });
  await page.getByRole("button", { name: /Sofía/ }).click();
  const list = page.getByRole("list");
  await expect(list).toContainText("📞 Missed call from Sofía · 9:41 PM");
  await expect(list).toContainText("📞 Call · 23 min");
  const text = await list.innerText();
  const order = ["before", "Missed call", "after", "Call · 23 min"].map((s) => text.indexOf(s));
  expect(order).toEqual([...order].sort((a, b) => a - b));
  expect(order.every((i) => i >= 0)).toBe(true);
});

test("missed_call_raises_unread", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), pablo()] });
  await page.getByRole("button", { name: /Pablo/ }).click();
  await page.evaluate((k) => (window as any).__mock.missed(k), SOFIA_KEY);
  await expect(page.getByLabel("1 unread")).toBeVisible();
  await page.getByRole("button", { name: /Sofía/ }).click();
  await expect(page.getByRole("list")).toContainText("📞 Missed call from Sofía");
});

// ---- Screen share and camera -------------------------------------------------

const stage = (page: Page) => page.getByRole("region", { name: "Video", exact: true });
type SentFrame = { kind: "screen" | "camera"; key: boolean; size: number; ts: number; at: number };
const sentFrames = (page: Page): Promise<SentFrame[]> => page.evaluate(() => (window as any).__mock.videoSent);
const configs = (page: Page): Promise<VideoEncoderConfig[]> => page.evaluate(() => (window as any).__configs);
const shareButton = (page: Page) => callBar(page).getByRole("button", { name: "Share screen", exact: true });

/** Keeps the captured streams and every encoder setup where tests can see them. */
function spyVideo() {
  const w = window as any;
  w.__configs = [];
  // Every chunk the encoder made, in order.
  w.__encoded = [];
  const Encoder = VideoEncoder;
  w.VideoEncoder = class extends Encoder {
    constructor(init: VideoEncoderInit) {
      super({
        ...init,
        output: (c, m) => {
          w.__encoded.push({ ts: c.timestamp, key: c.type === "key" });
          init.output(c, m);
        },
      });
    }
  };
  const configure = VideoEncoder.prototype.configure;
  VideoEncoder.prototype.configure = function (this: VideoEncoder, c: VideoEncoderConfig) {
    w.__configs.push({ ...c });
    return configure.call(this, c);
  };
  const md = navigator.mediaDevices;
  const gdm = md.getDisplayMedia.bind(md);
  md.getDisplayMedia = async (o?: DisplayMediaStreamOptions) => (w.__share = await gdm(o));
  const gum = md.getUserMedia.bind(md);
  md.getUserMedia = async (o?: MediaStreamConstraints) => {
    const s = await gum(o);
    if (o?.video) w.__camera = s;
    return s;
  };
}

/** The screen picker says no after `ms` (quickly: refused; slowly: cancelled by a person). */
function refuseScreen(ms: number) {
  navigator.mediaDevices.getDisplayMedia = () =>
    new Promise((_, no) => setTimeout(() => no(new DOMException("Permission denied", "NotAllowedError")), ms));
}

async function sharing(page: Page, cfg: Record<string, unknown> = {}) {
  await page.addInitScript(spyVideo);
  await inCall(page, cfg);
  await shareButton(page).click();
  await expect(stage(page)).toContainText("You're sharing your screen");
}

test("share_sends_encoded_frames", async ({ page }) => {
  await sharing(page);
  await expect.poll(async () => (await sentFrames(page)).length).toBeGreaterThan(10);
  const frames = await sentFrames(page);
  expect(frames[0]).toMatchObject({ kind: "screen", key: true });
  expect(frames.every((f) => f.size > 10)).toBe(true);
  const set = (await calls(page, "video_set"))[0].args;
  expect(set.kind).toBe("screen");
  expect(set.codec).toMatch(/^(avc1\.(64|4D|42)002A|vp09\.00\.40\.08|vp8)$/);
  // The peer lost frames: the next frame is a keyframe.
  const before = (await sentFrames(page)).length;
  await page.evaluate(() => (window as any).__mock.emit("ui-event", { type: "video_keyframe", kind: "screen" }));
  await expect
    .poll(async () => (await sentFrames(page)).slice(before, before + 4).some((f) => f.key))
    .toBe(true);
});

test("share_screen_and_stop", async ({ page }) => {
  await sharing(page);
  await callBar(page).getByRole("button", { name: "Stop sharing", exact: true }).click();
  await expect(stage(page)).toHaveCount(0);
  expect((await calls(page, "video_set")).at(-1).args).toEqual({ kind: "screen", codec: null });
  expect(await page.evaluate(() => (window as any).__share.getVideoTracks()[0].readyState)).toBe("ended");
  const n = (await sentFrames(page)).length;
  await page.waitForTimeout(400);
  expect((await sentFrames(page)).length).toBeLessThanOrEqual(n + 1);
  await expect(shareButton(page)).toBeVisible();
});

test("share_cancel_does_nothing", async ({ page }) => {
  await page.addInitScript(refuseScreen, 1500);
  await inCall(page);
  await shareButton(page).click();
  await page.waitForTimeout(1800);
  await expect(stage(page)).toHaveCount(0);
  await expect(callBar(page).getByRole("status")).toHaveCount(0);
  expect(await calls(page, "video_set")).toHaveLength(0);
  await expect(shareButton(page)).toBeEnabled();
});

test("screen_permission_text_on_mac", async ({ page }) => {
  await page.addInitScript(refuseScreen, 10);
  await inCall(page, { os: "macos" });
  await shareButton(page).click();
  await expect(callBar(page).getByRole("status")).toHaveText(
    "YaKluu isn't allowed to record the screen. In System Settings → Privacy & Security → Screen & System Audio Recording, switch YaKluu on, then quit and reopen YaKluu.",
  );
  expect(await calls(page, "video_set")).toHaveLength(0);
});

test("share_stops_when_the_track_ends", async ({ page }) => {
  await sharing(page);
  // The shared window closed, or the system's own "Stop sharing" was pressed.
  await page.evaluate(() => (window as any).__share.getVideoTracks()[0].dispatchEvent(new Event("ended")));
  await expect(stage(page)).toHaveCount(0);
  expect((await calls(page, "video_set")).at(-1).args).toEqual({ kind: "screen", codec: null });
  await expect(shareButton(page)).toBeVisible();
});

test("camera_on_off_with_preview", async ({ page }) => {
  await page.addInitScript(spyVideo);
  await inCall(page);
  await callBar(page).getByRole("button", { name: "Camera", exact: true }).click();
  const preview = stage(page).getByRole("img", { name: "Your camera" });
  await expect(preview).toBeVisible();
  await expect.poll(async () => (await sentFrames(page)).filter((f) => f.kind === "camera").length).toBeGreaterThan(3);
  expect((await calls(page, "video_set"))[0].args.kind).toBe("camera");
  await callBar(page).getByRole("button", { name: "Camera off", exact: true }).click();
  await expect(stage(page)).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).__camera.getVideoTracks()[0].readyState)).toBe("ended");
});

test("peer_frames_are_drawn", async ({ page }) => {
  // The mock hands our own frames back as the peer's.
  await sharing(page, { video_loopback: true });
  const screen = stage(page).getByRole("img", { name: "Sofía's screen" });
  await expect(screen).toBeVisible();
  await expect
    .poll(() =>
      page.evaluate(() => {
        const c = document.querySelector<HTMLCanvasElement>("canvas[aria-label=\"Sofía's screen\"]");
        if (!c || !c.width) return 0;
        const px = c.getContext("2d")!.getImageData(0, 0, c.width, c.height).data;
        let lit = 0;
        for (let i = 0; i < px.length; i += 4 * 97) if (px[i] + px[i + 1] + px[i + 2] > 30) lit++;
        return lit;
      }),
    )
    .toBeGreaterThan(10);
});

test("peer_screen_shows_and_full_screen", async ({ page }) => {
  await inCall(page);
  await page.evaluate(() => (window as any).__mock.callEvent({ peer_screen: "vp8" }));
  await expect(stage(page).getByRole("img", { name: "Sofía's screen" })).toBeVisible();
  await stage(page).getByRole("button", { name: "Full screen" }).click();
  await expect.poll(() => page.evaluate(() => document.fullscreenElement?.getAttribute("aria-label") ?? null)).toBe("Video");
  await page.evaluate(() => document.exitFullscreen());
  await page.evaluate(() => (window as any).__mock.callEvent({ peer_screen: null }));
  await expect(stage(page)).toHaveCount(0);
});

test("unsupported_codec_says_so", async ({ page }) => {
  await inCall(page);
  await page.evaluate(() => (window as any).__mock.callEvent({ peer_screen: "hev1.9.9.L999" }));
  await expect(stage(page)).toContainText("This video can't be played here.");
});

test("call_end_stops_capture", async ({ page }) => {
  await sharing(page);
  await callBar(page).getByRole("button", { name: "Camera", exact: true }).click();
  await expect(stage(page).getByRole("img", { name: "Your camera" })).toBeVisible();
  await page.evaluate(() => (window as any).__mock.endCall("completed", "call", 5));
  await expect(stage(page)).toHaveCount(0);
  const states = await page.evaluate(() => [
    (window as any).__share.getVideoTracks()[0].readyState,
    (window as any).__camera.getVideoTracks()[0].readyState,
  ]);
  expect(states).toEqual(["ended", "ended"]);
});

test("relay_caps_quality", async ({ page }) => {
  await sharing(page);
  await expect.poll(async () => (await configs(page)).length).toBeGreaterThan(0);
  expect((await configs(page))[0]).toMatchObject({ framerate: 60, bitrate: 6_000_000 });
  await page.evaluate(() => (window as any).__mock.callEvent({ path: "relay" }));
  await expect.poll(async () => (await configs(page)).at(-1)).toMatchObject({ framerate: 30, bitrate: 2_500_000 });
  expect((await configs(page)).at(-1)!.width).toBeLessThanOrEqual(1280);
});

test("bitrate_falls_on_drops", async ({ page }) => {
  await sharing(page);
  await page.evaluate(() => (window as any).__mock.setVideoDrop(true));
  await expect.poll(async () => (await configs(page)).at(-1)?.bitrate).toBe(4_200_000);
  // At most once a second.
  await page.waitForTimeout(500);
  expect((await configs(page)).at(-1)?.bitrate).toBe(4_200_000);
  // A dropped frame is followed by a keyframe.
  const n = (await sentFrames(page)).length;
  await page.evaluate(() => (window as any).__mock.setVideoDrop(false));
  await expect.poll(async () => (await sentFrames(page)).slice(n).some((f) => f.key)).toBe(true);
  // 4 s without drops: it climbs back.
  await expect.poll(async () => (await configs(page)).at(-1)?.bitrate, { timeout: 7000 }).toBe(4_830_000);
});

test("quality_setting_is_kept", async ({ page }) => {
  const box = await openVoice(page, {}, spyVideo);
  const pick = box.getByRole("combobox", { name: "Screen share quality" });
  await expect(pick).toHaveValue("1080p60");
  await pick.selectOption("720p30");
  await expect.poll(async () => (await calls(page, "set_voice_settings")).at(-1)?.args.settings.screen_quality).toBe("720p30");
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog", { name: "Settings" })).toHaveCount(0);
  await page.getByRole("button", { name: /Sofía/ }).first().click();
  await page.evaluate((k) => (window as any).__mock.ring(k), SOFIA_KEY);
  await popup(page).getByRole("button", { name: "Accept", exact: true }).click();
  await shareButton(page).click();
  await expect.poll(async () => (await configs(page))[0]).toMatchObject({ framerate: 30, bitrate: 2_500_000 });
});

/** The encoder hands chunks out `ms` late, as a busy hardware encoder can. */
function slowEncoder(ms: number) {
  const Encoder = VideoEncoder;
  (window as any).VideoEncoder = class extends Encoder {
    constructor(init: VideoEncoderInit) {
      super({ ...init, output: (c, m) => void setTimeout(() => init.output(c, m), ms) });
    }
  };
}

test("local_drop_waits_for_keyframe", async ({ page }) => {
  // Each send takes a while, so frames back up in the page and some are dropped there.
  await page.addInitScript(slowEncoder, 150);
  await sharing(page, { delay: { video_send: 60 } });
  await page.waitForTimeout(2500);
  const encoded: { ts: number; key: boolean }[] = await page.evaluate(() => (window as any).__encoded);
  const sent = new Set((await sentFrames(page)).filter((f) => f.kind === "screen").map((f) => f.ts));
  expect(encoded.length).toBeGreaterThan(sent.size);
  // A delta only goes if the frame before it went: the other side could not decode it otherwise.
  const broken = encoded.filter((c, i) => i > 0 && !c.key && sent.has(c.ts) && !sent.has(encoded[i - 1].ts));
  expect(broken).toEqual([]);
});

test("drops_dont_flood_keyframes", async ({ page }) => {
  await sharing(page);
  await page.evaluate(() => (window as any).__mock.setVideoDrop(true));
  const from = Date.now();
  await page.waitForTimeout(2000);
  const keys = (await sentFrames(page)).filter((f) => f.key && f.at >= from);
  // At most one every 500 ms (plus the regular one every 2 s).
  expect(keys.length).toBeLessThanOrEqual(6);
});

test("reconnecting_keeps_quality", async ({ page }) => {
  await sharing(page);
  await page.evaluate(() => (window as any).__mock.setVideoAnswer("paused"));
  await page.waitForTimeout(2500);
  expect((await configs(page)).at(-1)?.bitrate).toBe(6_000_000);
  const n = (await sentFrames(page)).length;
  await page.evaluate(() => (window as any).__mock.setVideoAnswer("sent"));
  // Frames go again starting with a keyframe.
  await expect.poll(async () => (await sentFrames(page)).slice(n).some((f) => f.key)).toBe(true);
  await page.waitForTimeout(300);
  const after = (await sentFrames(page)).slice(n);
  expect(after.findIndex((f) => f.key)).toBeLessThanOrEqual(2);
});

test("screen_refusal_when_recording_is_allowed", async ({ page }) => {
  // The setting is on, yet the Mac refused: don't send them to the setting.
  await page.addInitScript(refuseScreen, 10);
  await inCall(page, { os: "macos", screen_allowed: true });
  await shareButton(page).click();
  await expect(callBar(page).getByRole("status")).toHaveText(
    "This Mac didn't let YaKluu share the screen. Try again, or share a single window instead.",
  );
});

// ---- GIFs and link previews ------------------------------------------------

const GIFS = [
  { id: "g1", title: "Happy cat", width: 200, height: 150 },
  { id: "g2", title: "Dancing dog", width: 100, height: 100 },
];
const CARD = {
  url: "https://example.com/post",
  title: "A great post",
  description: "All about it",
  site: "Example",
  image: null,
  has_image: false,
  width: null,
  height: null,
};

async function withGifs(page: Page, cfg: Record<string, unknown> = {}) {
  await withMedia(page, { gifs: GIFS, ...cfg });
}

test("gif_picker_searches_and_sends", async ({ page }) => {
  await withGifs(page);
  await page.getByRole("button", { name: "GIFs" }).click();
  const picker = page.getByRole("dialog", { name: "GIFs" });
  await expect(picker.getByRole("tab", { name: "Search" })).toHaveAttribute("aria-selected", "true");
  await expect(picker).toContainText("Searches go to KLIPY");
  await expect(picker.getByRole("button", { name: "Send GIF Happy cat" })).toBeVisible();
  await picker.getByLabel("Search GIFs").fill("dog");
  await expect(picker.getByRole("button", { name: "Send GIF Happy cat" })).toBeHidden();
  expect(await page.evaluate(() => (window as any).__mock.gifQueries)).toEqual(["", "dog"]);
  await shot(page, "gif_picker_search");
  await picker.getByRole("button", { name: "Send GIF Dancing dog" }).click();
  await expect(picker).toBeHidden();
  const sent = await calls(page, "send");
  expect(sent).toHaveLength(1);
  expect(sent[0].args.body).toBe("");
  expect(sent[0].args.attachments).toHaveLength(1);
  await expect(page.locator(".msg").last()).toHaveAttribute("data-id", /.+/);
  // The picker toggles, and closes with Escape.
  await page.getByRole("button", { name: "GIFs" }).click();
  await expect(picker).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(picker).toBeHidden();
});

test("gif_picker_hides_search_without_key", async ({ page }) => {
  await withGifs(page, { gif_available: false, saved_favorites: [{ id: "f1", name: "wave.gif", width: 10, height: 10 }] });
  await page.getByRole("button", { name: "GIFs" }).click();
  const picker = page.getByRole("dialog", { name: "GIFs" });
  await expect(picker.getByRole("tab", { name: /Favorites/ })).toHaveAttribute("aria-selected", "true");
  await expect(picker.getByRole("tab", { name: "Search" })).toHaveCount(0);
  await expect(picker.getByRole("button", { name: "Send GIF wave.gif" })).toBeVisible();
  expect(await calls(page, "gif_search")).toHaveLength(0);
  await picker.getByRole("button", { name: "Send GIF wave.gif" }).click();
  await expect(picker).toBeHidden();
  expect(await calls(page, "gif_send_saved")).toHaveLength(1);
  expect((await calls(page, "send"))[0].args.attachments).toHaveLength(1);
});

test("gif_search_off_in_settings_hides_search", async ({ page }) => {
  await withGifs(page, { gif_search: false });
  await page.getByRole("button", { name: "GIFs" }).click();
  const picker = page.getByRole("dialog", { name: "GIFs" });
  await expect(picker.getByRole("tab", { name: /Favorites/ })).toHaveAttribute("aria-selected", "true");
  await expect(picker.getByRole("tab", { name: "Search" })).toHaveCount(0);
  expect(await calls(page, "gif_search")).toHaveLength(0);
});

test("gif_star_from_search_shows_in_favorites", async ({ page }) => {
  await withGifs(page);
  await page.getByRole("button", { name: "GIFs" }).click();
  const picker = page.getByRole("dialog", { name: "GIFs" });
  await picker.getByRole("button", { name: "Send GIF Happy cat" }).hover();
  await picker.getByRole("button", { name: "Add Happy cat to favorites" }).click();
  await expect(picker.getByRole("button", { name: "Add Happy cat to favorites" })).toBeDisabled();
  await picker.getByRole("tab", { name: /Favorites/ }).click();
  await expect(picker.getByRole("button", { name: "Send GIF Happy cat.gif" })).toBeVisible();
  await picker.getByRole("button", { name: "Send GIF Happy cat.gif" }).hover();
  await picker.getByRole("button", { name: "Remove Happy cat.gif" }).click();
  await expect(picker.getByRole("button", { name: "Send GIF Happy cat.gif" })).toBeHidden();
  await expect(picker).toContainText("No favorites yet");
});

test("gif_favorite_from_chat_shows_in_favorites", async ({ page }) => {
  await withGifs(page);
  await page.evaluate((k) => (window as any).__mock.receiveMedia(k, [
    { id: "a1".repeat(16), name: "party.gif", mime: "image/gif", size: 5000, kind: "image", state: "done", has_thumb: true, width: 40, height: 30, duration_ms: null },
  ]), SOFIA_KEY);
  await page.getByRole("button", { name: "Open photo party.gif" }).click({ button: "right" });
  await page.getByRole("menuitem", { name: "Add to favorite GIFs" }).click();
  await expect(page.getByRole("status")).toContainText("Added to favorite GIFs");
  await page.getByRole("button", { name: "GIFs" }).click();
  const picker = page.getByRole("dialog", { name: "GIFs" });
  await picker.getByRole("tab", { name: /Favorites/ }).click();
  await expect(picker.getByRole("button", { name: "Send GIF party.gif" })).toBeVisible();
});

test("gif_menu_item_only_for_gifs", async ({ page }) => {
  await withGifs(page);
  await page.evaluate((k) => (window as any).__mock.receiveMedia(k, [
    { id: "a2".repeat(16), name: "photo.png", mime: "image/png", size: 5000, kind: "image", state: "done", has_thumb: true, width: 40, height: 30, duration_ms: null },
  ]), SOFIA_KEY);
  await page.getByRole("button", { name: "Open photo photo.png" }).click({ button: "right" });
  await expect(page.getByRole("menuitem", { name: "Save as…" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Add to favorite GIFs" })).toHaveCount(0);
});

test("gif_upload_and_remove", async ({ page }) => {
  await withGifs(page, { pick: ["/home/u/dance.gif"] });
  await page.getByRole("button", { name: "GIFs" }).click();
  const picker = page.getByRole("dialog", { name: "GIFs" });
  await picker.getByRole("tab", { name: "Uploads" }).click();
  await expect(picker).toContainText("No uploads yet");
  await picker.getByRole("button", { name: "Add GIF files" }).click();
  await expect(picker.getByRole("button", { name: "Send GIF dance.gif" })).toBeVisible();
  // Something that isn't a GIF is refused, with the reason.
  await page.evaluate(() => (window as any).__mock.setPick(["/home/u/pic.png"]));
  await picker.getByRole("button", { name: "Add GIF files" }).click();
  await expect(picker.getByRole("alert")).toHaveText("Only GIF files can be added here.");
  await picker.getByRole("button", { name: "Send GIF dance.gif" }).hover();
  await picker.getByRole("button", { name: "Remove dance.gif" }).click();
  await expect(picker.getByRole("button", { name: "Send GIF dance.gif" })).toBeHidden();
  expect(await calls(page, "gif_remove")).toHaveLength(1);
});

test("link_preview_chip_appears_and_is_sent", async ({ page }) => {
  await withGifs(page, { previews: { [CARD.url]: CARD } });
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.fill(`read this ${CARD.url}.`);
  const draft = page.locator(".compose").getByRole("group", { name: "Link preview: A great post" });
  await expect(draft).toBeVisible();
  expect(await page.evaluate(() => (window as any).__mock.previewAsked)).toEqual([CARD.url]);
  await shot(page, "link_preview_draft");
  await box.press("Enter");
  const sent = await calls(page, "send");
  expect(sent[0].args.preview).toBe(CARD.url);
  await expect(draft).toBeHidden();
  const msg = page.locator(".msg").last();
  await expect(msg.getByRole("group", { name: "Link preview: A great post" })).toContainText("All about it");
  // The link in the text and the card's title open in the browser, not in the window.
  await msg.getByRole("link", { name: CARD.url }).click();
  await msg.getByRole("link", { name: "A great post" }).click();
  await expect.poll(() => page.evaluate(() => (window as any).__mock.opened)).toEqual([CARD.url, CARD.url]);
  await expect(page).toHaveURL(/localhost/);
});

test("link_preview_chip_can_be_removed", async ({ page }) => {
  await withGifs(page, { previews: { [CARD.url]: CARD } });
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.fill(`see ${CARD.url}`);
  await page.getByRole("button", { name: "Remove link preview" }).click();
  await expect(page.locator(".compose").getByRole("group", { name: /Link preview/ })).toBeHidden();
  // Typing more, or editing the link and putting it back, doesn't bring it back.
  await box.pressSequentially(" ok");
  await page.waitForTimeout(800);
  await box.fill(`see ${CARD.url.slice(0, -1)}`);
  await page.waitForTimeout(800);
  await box.fill(`see ${CARD.url} ok`);
  await page.waitForTimeout(800);
  await expect(page.locator(".compose").getByRole("group", { name: /Link preview/ })).toBeHidden();
  await box.press("Enter");
  expect((await calls(page, "send"))[0].args.preview).toBeUndefined();
});

test("stale_preview_is_ignored_after_text_changes", async ({ page }) => {
  await withGifs(page, { previews: { [CARD.url]: CARD }, delay: { link_preview: 600 } });
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.fill(`see ${CARD.url}`);
  // The link goes away while its preview is still being fetched.
  await page.waitForTimeout(800);
  await box.fill("never mind");
  await page.waitForTimeout(900);
  await expect(page.locator(".compose").getByRole("group", { name: /Link preview/ })).toBeHidden();
  await box.press("Enter");
  expect((await calls(page, "send"))[0].args.preview).toBeUndefined();
});

test("received_preview_card_shows", async ({ page }) => {
  await withGifs(page);
  await page.evaluate(
    ({ k, c }) => (window as any).__mock.receive(k, `look ${c.url}`, [], c),
    { k: SOFIA_KEY, c: { ...CARD, image: "data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==", width: 1, height: 1 } },
  );
  const card = page.locator(".msg").last().getByRole("group", { name: "Link preview: A great post" });
  await expect(card).toContainText("Example");
  await expect(card).toContainText("All about it");
  await expect(card.locator("img")).toHaveAttribute("src", /^data:image\/gif/);
});

test("youtube_card_loads_player_only_on_click", async ({ page }) => {
  await withGifs(page);
  const yt = { ...CARD, url: "https://www.youtube.com/watch?v=dQw4w9WgXcQ", title: "A video", site: "YouTube" };
  const asked: string[] = [];
  page.on("request", (r) => {
    if (/youtube/.test(r.url())) asked.push(r.url());
  });
  await page.route(/youtube-nocookie\.com/, (route) => route.fulfill({ contentType: "text/html", body: "<p>player</p>" }));
  await page.evaluate(({ k, c }) => (window as any).__mock.receive(k, c.url, [], c), { k: SOFIA_KEY, c: yt });
  const card = page.locator(".msg").last().getByRole("group", { name: "Link preview: A video" });
  await expect(card.getByRole("button", { name: "Play video A video" })).toBeVisible();
  await page.waitForTimeout(300);
  expect(asked).toEqual([]);
  await card.getByRole("button", { name: "Play video A video" }).click();
  const frame = card.locator("iframe");
  await expect(frame).toHaveAttribute("src", "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?autoplay=1");
  // The player can't navigate YaKluu's own window.
  const sandbox = (await frame.getAttribute("sandbox")) ?? "";
  expect(sandbox).toContain("allow-scripts");
  expect(sandbox).not.toContain("allow-top-navigation");
  await expect.poll(() => asked.some((u) => u.startsWith("https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ"))).toBe(true);
});

test("link_previews_setting_off_fetches_nothing", async ({ page }) => {
  await withGifs(page, { previews: { [CARD.url]: CARD } });
  await page.getByRole("button", { name: "Settings" }).click();
  const sw = page.getByRole("switch", { name: "Link previews" });
  await expect(sw).toHaveAttribute("aria-checked", "true");
  await expect(page.getByRole("dialog", { name: "Settings" })).toContainText("that site sees your internet address");
  await sw.click();
  await expect(sw).toHaveAttribute("aria-checked", "false");
  expect((await calls(page, "set_extras_setting"))[0].args).toEqual({ name: "link_previews", on: false });
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.getByPlaceholder(/Message Sofía/).fill(`see ${CARD.url}`);
  await page.waitForTimeout(900);
  await expect(page.locator(".compose").getByRole("group", { name: /Link preview/ })).toBeHidden();
});

test("settings_hide_gif_switch_without_key", async ({ page }) => {
  await withGifs(page, { gif_available: false });
  await page.getByRole("button", { name: "Settings" }).click();
  await expect(page.getByRole("switch", { name: "Link previews" })).toBeVisible();
  await expect(page.getByRole("switch", { name: "GIF search" })).toHaveCount(0);
});

test("gif_star_is_disabled_while_saving", async ({ page }) => {
  await withGifs(page, { delay: { gif_favorite_hit: 400 } });
  await page.getByRole("button", { name: "GIFs" }).click();
  const picker = page.getByRole("dialog", { name: "GIFs" });
  await picker.getByRole("button", { name: "Send GIF Happy cat" }).hover();
  const star = picker.getByRole("button", { name: "Add Happy cat to favorites" });
  await star.click();
  await star.click({ force: true, timeout: 200 }).catch(() => {});
  await page.waitForTimeout(600);
  expect(await calls(page, "gif_favorite_hit")).toHaveLength(1);
});

// ---- Custom emoji ------------------------------------------------------------------

const PIC = (() => {
  const p = new PNG({ width: 16, height: 16 });
  for (let i = 0; i < 256; i++) p.data.set([255, (i % 16) * 16, 90, 255], i * 4);
  return `data:image/png;base64,${PNG.sync.write(p).toString("base64")}`;
})();
const CAT = { name: "cat", hash: "c1".repeat(32) };
const DOG = { name: "dog", hash: "d1".repeat(32) };
const THEIR_CAT = { name: "cat", hash: "c2".repeat(32) };

async function withEmojis(page: Page, cfg: Record<string, unknown> = {}) {
  await open(page, {
    first_run: false, contacts: [sofia()], my_emojis: [CAT], their_emojis: { [SOFIA_KEY]: [DOG, THEIR_CAT] },
    emoji_images: { [CAT.hash]: PIC, [DOG.hash]: PIC, [THEIR_CAT.hash]: PIC }, ...cfg,
  });
  await page.getByRole("button", { name: /Sofía/ }).click();
}

const theirMessage = (extra: Record<string, unknown>) => ({
  id: "e1".repeat(16), contact: SOFIA_KEY, from_me: false, ts: Date.now() - 5000, body: "", reply_to: null,
  edited: false, pinned: false, status: "received", reactions: [], attachments: [], ...extra,
});

test("custom_emoji_from_the_picker_is_sent_and_shown", async ({ page }) => {
  await withEmojis(page);
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await expect(picker.getByRole("group", { name: "Your emoji" }).locator("img")).toHaveCount(1);
  const theirs = picker.getByRole("group", { name: "Sofía's emoji" });
  // Their :cat: is marked, because I have one too.
  await expect(theirs.locator("img")).toHaveCount(2);
  await shot(page, "custom_emoji_picker");
  await theirs.getByRole("button", { name: ":cat~2:" }).click();
  await picker.getByPlaceholder("Search emoji").fill("dog");
  await picker.getByRole("button", { name: ":dog:", exact: true }).click();
  const box = page.getByPlaceholder(/Message Sofía/);
  await expect(box).toHaveValue(":cat~2::dog:");
  await page.keyboard.press("Escape");
  await box.fill(":cat~2::dog: at 10:30:45 :nope: https://x.test/:dog:/a");
  await box.press("Enter");
  const text = page.locator(".msg .text").last();
  await expect(text.locator("img")).toHaveCount(2);
  await expect(text.locator("img").first()).toHaveAttribute("alt", ":cat~2:");
  await expect(text).toHaveText("at 10:30:45 :nope: https://x.test/:dog:/a");
  // The chat list and a pin show it too.
  await expect(page.getByRole("navigation").locator("img.ce")).toHaveCount(2);
  await page.locator(".msg").last().click({ button: "right" });
  await page.getByRole("menuitem", { name: "Pin message" }).click();
  await expect(page.locator(".pinbar img.ce")).toHaveCount(2);
  await page.getByRole("button", { name: "Pinned messages" }).click();
  await expect(page.getByRole("dialog", { name: "Pinned messages" }).locator("img.ce")).toHaveCount(2);
  await shot(page, "custom_emoji_message");
});

test("custom_emoji_reaction_toggles", async ({ page }) => {
  await withEmojis(page, { messages: { [SOFIA_KEY]: [theirMessage({ body: "hey" })] } });
  const msg = page.locator(".msg", { hasText: "hey" });
  await msg.hover();
  await msg.getByTitle("Add reaction").click();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await picker.getByRole("button", { name: ":cat:", exact: true }).click();
  await expect(picker).toBeHidden();
  await expect(msg.locator(".react img")).toHaveAttribute("alt", ":cat:");
  await expect(msg.locator(".react")).toHaveText("1");
  await msg.locator(".react").click();
  await expect(msg.locator(".react")).toHaveCount(0);
  const sent = await calls(page, "react");
  expect(sent.map((c: any) => [c.args.emoji, c.args.on])).toEqual([[":cat:", true], [":cat:", false]]);
});

test("custom_emoji_shows_its_name_until_the_picture_arrives", async ({ page }) => {
  const late = { name: "late", hash: "ee".repeat(32) };
  await withEmojis(page, { messages: { [SOFIA_KEY]: [theirMessage({ body: "look :late:", emojis: [late] })] } });
  const text = page.locator(".msg .text");
  await expect(text).toHaveText("look :late:");
  await expect.poll(async () => (await calls(page, "emoji_image")).length).toBeGreaterThan(0);
  await expect(text.locator("img")).toHaveCount(0);
  await page.evaluate(([h, u]) => (window as any).__mock.emojiArrives(h, u), [late.hash, PIC]);
  await expect(text.locator("img")).toHaveAttribute("alt", ":late:");
});

test("pictures_arriving_one_by_one_are_asked_for_once_each", async ({ page }) => {
  // A first sync: the list is here, its pictures come one at a time.
  const list = Array.from({ length: 30 }, (_, i) => ({ name: `e${i + 10}`, hash: (i + 10).toString(16).padStart(64, "0") }));
  await withEmojis(page, { my_emojis: [], their_emojis: { [SOFIA_KEY]: list } });
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  await expect.poll(async () => (await calls(page, "emoji_image")).length).toBe(30);
  const lists = (await calls(page, "custom_emojis")).length;
  for (const e of list) await page.evaluate(([h, u]) => (window as any).__mock.emojiArrives(h, u), [e.hash, PIC]);
  const theirs = page.getByRole("dialog", { name: "Emoji" }).getByRole("group", { name: "Sofía's emoji" });
  await expect(theirs.locator("img")).toHaveCount(30);
  expect(await calls(page, "emoji_image")).toHaveLength(60);
  expect(await calls(page, "custom_emojis")).toHaveLength(lists);
});

test("picture_arriving_while_its_asked_for_still_shows", async ({ page }) => {
  const late = { name: "late", hash: "ee".repeat(32) };
  // The first answer ("not here") takes a while; the picture arrives meanwhile.
  await withEmojis(page, { emoji_ms: 400, messages: { [SOFIA_KEY]: [theirMessage({ body: ":late:", emojis: [late] })] } });
  await expect.poll(async () => (await calls(page, "emoji_image")).filter((c: any) => c.args.hash === late.hash).length).toBe(1);
  await page.evaluate(([h, u]) => (window as any).__mock.emojiArrives(h, u), [late.hash, PIC]);
  await expect(page.locator(".msg .text img")).toHaveAttribute("alt", ":late:");
});

test("reply_shows_the_custom_emoji_it_answers", async ({ page }) => {
  await withEmojis(page, { messages: { [SOFIA_KEY]: [
    theirMessage({ body: ":dog:", emojis: [DOG] }),
    theirMessage({ id: "e2".repeat(16), ts: Date.now(), body: "yes", reply_to: "e1".repeat(16) }),
  ] } });
  await expect(page.locator(".reply img")).toHaveAttribute("alt", ":dog:");
});

test("emoji_settings_add_rename_delete", async ({ page }) => {
  await withEmojis(page, { pick: ["/home/u/party.gif", "/home/u/notes.txt"] });
  // The picker's ＋ leads there.
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  await page.getByRole("button", { name: "Add your own emoji" }).click();
  await expect(page.getByRole("dialog", { name: "Emoji" })).toBeHidden();
  const mine = page.getByRole("dialog", { name: "Settings" }).getByRole("group", { name: "Your emoji" });
  await expect(mine).toContainText("Your emoji (1)");
  await mine.getByRole("button", { name: "Add emoji" }).click();
  // The bad file is named; the good one before it was added.
  await expect(mine.getByRole("alert")).toContainText("notes.txt");
  const name = mine.getByLabel("Name of party");
  await expect(name).toHaveValue("party");
  await name.fill("no way");
  await name.press("Enter");
  await expect(mine.getByRole("alert")).toContainText("Use 2 to 28 letters");
  await expect(name).toHaveValue("party");
  await name.fill("fiesta");
  await name.press("Enter");
  await expect(mine.getByLabel("Name of fiesta")).toBeVisible();
  await shot(page, "custom_emoji_settings");
  // Enter renamed it without saving and closing Settings.
  expect(await calls(page, "set_profile")).toHaveLength(0);
  await mine.getByRole("button", { name: "Delete cat" }).click();
  await expect(mine).toContainText("Your emoji (1)");
  await page.getByRole("button", { name: "Cancel" }).click();
  await page.getByRole("button", { name: "Emoji", exact: true }).click();
  const group = page.getByRole("dialog", { name: "Emoji" }).getByRole("group", { name: "Your emoji" });
  await expect(group.getByRole("button", { name: ":fiesta:" })).toBeVisible();
  await expect(group.getByRole("button", { name: ":cat:" })).toHaveCount(0);
});

// ---- The vault ----

const HOUR = 3600e3;
let vaultN = 0;
const item = (extra: Record<string, unknown> = {}) => ({
  id: (++vaultN).toString(16).padStart(32, "c"), contact: SOFIA_KEY, folder: "", name: "notes.txt", size: 2048,
  ts: Date.now() - vaultN * 1000, note: "", mine: false, state: "done", delivered: false, gone: false, ...extra,
});

async function withVault(page: Page, vault: unknown[], cfg: Record<string, unknown> = {}) {
  await open(page, { first_run: false, contacts: [sofia(), { ...sofia("offline"), key: PABLO_KEY, name: "Pablo" }], vault, ...cfg });
  await page.getByRole("button", { name: /^Vault/ }).click();
  await expect(page.getByRole("heading", { name: "Vault" })).toBeVisible();
}
const drop = (page: Page, paths: string[]) =>
  page.evaluate((paths) => (window as any).__mock.emit("tauri://drag-drop", { paths, position: { x: 5, y: 5 } }), paths);
const entry = (page: Page, name: string) => page.getByRole("listitem", { name, exact: true });

test("vault_empty_says_how_it_works", async ({ page }) => {
  await withVault(page, []);
  await expect(page.getByText("Drop files or folders here")).toBeVisible();
  await expect(page.getByText(/both computers are on/)).toBeVisible();
  await shot(page, "vault_empty");
  // Picking a chat leaves the vault, and the chat isn't "being looked at" until then.
  await expect.poll(async () => (await calls(page, "set_viewing")).at(-1).args.contact).toBe(null);
  await page.getByRole("navigation").getByRole("button", { name: /Sofía/ }).click();
  await expect(page.getByPlaceholder(/Message Sofía/)).toBeVisible();
  await expect(page.getByRole("heading", { name: "Vault" })).toBeHidden();
  await page.getByRole("button", { name: "Shared files" }).click();
  await expect(page.getByRole("button", { name: "Sofía", exact: true })).toHaveAttribute("aria-pressed", "true");
});

test("vault_drop_asks_who_it_is_for", async ({ page }) => {
  await withVault(page, [item({ folder: "Map/v2", name: "old.txt" })]);
  // The page starts listening for drops a moment after it's drawn.
  await expect(async () => {
    await page.evaluate(() => (window as any).__mock.emit("tauri://drag-enter", { paths: ["/x"], position: { x: 5, y: 5 } }));
    await expect(page.getByText("Drop to add to the vault")).toBeVisible({ timeout: 200 });
  }).toPass();
  await drop(page, ["/home/u/map.rbxl", "C:\\Users\\u\\Lobby"]);
  await expect(page.getByText("Drop to add to the vault")).toBeHidden();
  const dlg = page.getByRole("dialog", { name: "Add 2 items to the vault" });
  await expect(dlg).toContainText("map.rbxl");
  await expect(dlg.getByText("Lobby", { exact: true })).toBeVisible();
  // Two people, no filter: nobody is picked for you.
  const add = dlg.getByRole("button", { name: "Add", exact: true });
  await expect(add).toBeDisabled();
  await dlg.getByLabel("For").selectOption({ label: "Sofía" });
  await dlg.getByLabel(/Folder/).fill("Map/v3");
  await dlg.getByLabel(/Note/).fill("new spawn");
  await shot(page, "vault_add");
  await add.click();
  await expect(dlg).toBeHidden();
  expect((await calls(page, "vault_add"))[0].args).toEqual({
    contact: SOFIA_KEY, paths: ["/home/u/map.rbxl", "C:\\Users\\u\\Lobby"], folder: "Map/v3", note: "new spawn",
  });
  await expect(page.getByRole("status")).toContainText("Added 2 files for Sofía");
});

test("vault_add_error_keeps_what_was_typed", async ({ page }) => {
  await withVault(page, [], { pick: ["/home/u/world.huge"] });
  await page.getByRole("button", { name: "Pablo", exact: true }).click();
  await page.getByRole("button", { name: "Add files" }).first().click();
  const dlg = page.getByRole("dialog", { name: "Add world.huge to the vault" });
  await expect(dlg.getByLabel("For")).toHaveValue(PABLO_KEY);
  await dlg.getByLabel(/Note/).fill("careful");
  await dlg.getByLabel(/Note/).press("Enter");
  await expect(dlg.getByRole("alert")).toHaveText("“world.huge” is bigger than 2 GB.");
  await expect(dlg.getByLabel(/Note/)).toHaveValue("careful");
  await page.keyboard.press("Escape");
  await expect(dlg).toBeHidden();
  await expect(page.getByRole("heading", { name: "Vault" })).toBeVisible();
});

test("vault_shows_versions_as_one_file", async ({ page }) => {
  const now = Date.now();
  const [v3, v2, v1] = [1, 2, 3].map((h) => item({ name: "map.rbxl", ts: now - h * HOUR, note: `v${4 - h}` }));
  // The same name from me, or for someone else, is another file.
  await withVault(page, [v3, v2, v1, item({ name: "map.rbxl", mine: true, state: "local", ts: now - 5 * HOUR }), item({ name: "map.rbxl", contact: PABLO_KEY, ts: now - 6 * HOUR })]);
  await expect(entry(page, "map.rbxl")).toHaveCount(3);
  const first = entry(page, "map.rbxl").first();
  await expect(first).toContainText("v3");
  await expect(first).not.toContainText("v1");
  await first.getByRole("button", { name: "2 older versions" }).click();
  const older = first.getByRole("list", { name: "Older versions of map.rbxl" });
  await expect(older.getByRole("listitem")).toHaveCount(2);
  await shot(page, "vault_versions");
  await older.getByRole("button", { name: "Save to Downloads" }).last().click();
  expect((await calls(page, "vault_save"))[0].args).toEqual({ ids: [v1.id], base: null, pick: false });
});

test("vault_folders_open_save_and_go_as_one", async ({ page }) => {
  const files = [
    item({ folder: "Lobby", name: "a.txt" }), item({ folder: "Lobby/scripts", name: "main.luau" }),
    item({ folder: "Lobby/scripts", name: "main.luau", ts: 5 }), item({ folder: "Lobby", name: "big.zip", state: "waiting" }),
  ];
  await withVault(page, files);
  const folder = entry(page, "Lobby");
  await expect(folder).toContainText("3 files");
  await expect(page.getByText("main.luau")).toHaveCount(0);
  await folder.getByRole("button", { name: /^Lobby/ }).click();
  await expect(entry(page, "main.luau")).toContainText("scripts");
  await shot(page, "vault_folder");
  // Only the newest of each, and only what's here.
  await folder.getByRole("button", { name: "Save folder to Downloads" }).click();
  expect((await calls(page, "vault_save"))[0].args).toEqual({ ids: [files[0].id, files[1].id], base: "Lobby", pick: false });
  await folder.getByRole("button", { name: "Remove folder" }).click();
  const dlg = page.getByRole("dialog", { name: "Remove Lobby?" });
  await expect(dlg).toContainText("only your copies");
  await dlg.getByRole("button", { name: "Remove", exact: true }).click();
  expect((await calls(page, "vault_remove"))[0].args.ids.sort()).toEqual(files.map((f) => f.id).sort());
  await expect(folder).toHaveCount(0);
});

test("vault_filter_and_search", async ({ page }) => {
  await withVault(page, [
    item({ name: "Árbol.png" }), item({ name: "main.luau", folder: "Lobby/scripts" }), item({ name: "sky.png", contact: PABLO_KEY, note: "for the lobby" }),
  ]);
  const people = page.getByRole("group", { name: "Show files with" });
  await people.getByRole("button", { name: "Pablo" }).click();
  await expect(entry(page, "sky.png")).toBeVisible();
  await expect(entry(page, "Árbol.png")).toHaveCount(0);
  await people.getByRole("button", { name: "Everyone" }).click();
  const search = page.getByRole("searchbox", { name: "Search the vault" });
  // Names, folders and notes; accents don't matter. Folders open up while searching.
  await search.fill("lobby");
  await expect(entry(page, "main.luau")).toBeVisible();
  await expect(entry(page, "sky.png")).toBeVisible();
  await search.fill("arbol");
  await expect(page.locator(".vault .entry")).toHaveCount(1);
  await search.fill("nope");
  await expect(page.getByText("Nothing matches “nope”.")).toBeVisible();
});

test("vault_says_where_each_file_is", async ({ page }) => {
  const mine = item({ name: "mine.zip", mine: true, state: "local" });
  const big = item({ name: "big.zip", state: "waiting", size: 1.5 * 2 ** 30 });
  await withVault(page, [
    mine, item({ name: "sent.zip", mine: true, state: "local", delivered: true }), big,
    item({ name: "for-pablo.zip", mine: true, state: "local", contact: PABLO_KEY }), item({ name: "lost.zip", state: "failed" }),
    item({ name: "coming.zip", state: "fetching", contact: PABLO_KEY }), item({ name: "kept.zip", gone: true }),
  ]);
  await expect(entry(page, "mine.zip")).toContainText("Not on Sofía's computer yet");
  await expect(entry(page, "for-pablo.zip")).toContainText("Waiting for Pablo's computer");
  await expect(entry(page, "coming.zip")).toContainText("Waiting for Pablo's computer");
  await expect(entry(page, "sent.zip")).toContainText("Delivered");
  await expect(entry(page, "kept.zip")).toContainText("Removed by Sofía");
  await expect(entry(page, "lost.zip").getByRole("button", { name: "Try again" })).toBeVisible();
  await expect(entry(page, "coming.zip").getByRole("button", { name: /Save/ })).toHaveCount(0);
  await expect(entry(page, "big.zip")).toContainText("1.5 GB");
  await shot(page, "vault_states");
  await entry(page, "big.zip").getByRole("button", { name: "Download" }).click();
  expect((await calls(page, "vault_download"))[0].args).toEqual({ id: big.id });
  const progress = (id: string, done: number) =>
    page.evaluate(([id, done]) => (window as any).__mock.emit("ui-event", { type: "vault_progress", id, done, total: 100 }), [id, done] as const);
  await progress(mine.id, 40);
  await expect(entry(page, "mine.zip")).toContainText("Sending 40%");
  await progress(big.id, 7);
  await expect(entry(page, "big.zip")).toContainText("Receiving 7%");
  await page.evaluate((id) => (window as any).__mock.vaultUpdate(id, { delivered: true }), mine.id);
  await expect(entry(page, "mine.zip")).toContainText("Delivered");
  await expect(entry(page, "mine.zip")).not.toContainText("40%");
});

test("vault_removing_mine_says_what_they_keep", async ({ page }) => {
  await withVault(page, [item({ name: "mine.zip", mine: true, state: "local", delivered: true }), item({ name: "theirs.zip" })]);
  await entry(page, "mine.zip").getByRole("button", { name: "Remove" }).click();
  await expect(page.getByRole("dialog")).toContainText("Sofía keeps any copy that already arrived");
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  await entry(page, "theirs.zip").getByRole("button", { name: "Remove" }).click();
  await expect(page.getByRole("dialog")).toContainText("only your copy");
  await page.getByRole("dialog").getByRole("button", { name: "Remove", exact: true }).click();
  await expect(entry(page, "theirs.zip")).toHaveCount(0);
  await expect(entry(page, "mine.zip")).toHaveCount(1);
});

test("vault_new_files_dot_and_chat_line", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), pablo()] });
  await page.getByRole("button", { name: /Sofía/ }).click();
  const btn = page.getByRole("button", { name: /^Vault/ });
  await expect(btn).toHaveAccessibleName("Vault");
  const two = [item({ ts: Date.now() }), item({ name: "b.txt", ts: Date.now() })];
  await page.evaluate(([k, two]) => (window as any).__mock.vaultArrives(k, two), [SOFIA_KEY, two] as const);
  await expect(btn).toHaveAccessibleName("Vault, 2 new");
  await expect(page.locator(".callline")).toContainText("Sofía added 2 files to the vault");
  await shot(page, "vault_chat_line");
  await page.locator(".callline").getByRole("button", { name: "Open the vault" }).click();
  // Opened from a chat: just that person's. The dot stays while you look, then it's old.
  await expect(page.getByRole("button", { name: "Sofía", exact: true })).toHaveAttribute("aria-pressed", "true");
  await expect(entry(page, "b.txt").getByText("New")).toBeVisible();
  await expect(btn).toHaveAccessibleName("Vault");
  await btn.click();
  await expect(page.getByPlaceholder(/Message Sofía/)).toBeVisible();
  await btn.click();
  await expect(entry(page, "b.txt")).toBeVisible();
  await expect(page.getByText("New", { exact: true })).toHaveCount(0);
});

test("vault_stays_quick_with_many_files", async ({ page }) => {
  await withVault(page, Array.from({ length: 1000 }, (_, i) => item({ name: `f${i}.txt` })));
  await expect(entry(page, "f0.txt")).toBeVisible();
  // A thousand files finishing one by one don't load the list a thousand times.
  const before = (await calls(page, "vault_list")).length;
  await page.evaluate(() => {
    for (let i = 0; i < 1000; i++) (window as any).__mock.emit("ui-event", { type: "vault" });
  });
  await page.waitForTimeout(600);
  expect((await calls(page, "vault_list")).length - before).toBeLessThan(6);
});

test("vault_drop_while_adding_is_asked_about_next", async ({ page }) => {
  await withVault(page, [], { vault_add_ms: 600 });
  await page.getByRole("button", { name: "Sofía", exact: true }).click();
  await drop(page, ["/home/u/one.txt"]);
  await page.getByRole("dialog").getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("button", { name: "Adding…" })).toBeVisible();
  await drop(page, ["/home/u/two.txt"]);
  await expect(page.getByRole("status")).toContainText("Added 1 file for Sofía");
  // What came in meanwhile hasn't been sent, and isn't forgotten.
  const dlg = page.getByRole("dialog", { name: "Add two.txt to the vault" });
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  expect((await calls(page, "vault_add")).map((c) => c.args.paths)).toEqual([["/home/u/one.txt"], ["/home/u/two.txt"]]);
});

test("vault_progress_stops_when_nothing_moves", async ({ page }) => {
  await page.clock.install();
  const mine = item({ name: "mine.zip", mine: true, state: "local" });
  const coming = item({ name: "coming.zip", state: "fetching" });
  await withVault(page, [mine, coming]);
  const progress = (id: string, done: number) =>
    page.evaluate(([id, done]) => (window as any).__mock.emit("ui-event", { type: "vault_progress", id, done, total: 100 }), [id, done] as const);
  const sofiaIs = (state: string) =>
    page.evaluate(([contact, state]) => (window as any).__mock.emit("ui-event", { type: "connection", contact, state }), [SOFIA_KEY, state] as const);
  await progress(mine.id, 40);
  await progress(coming.id, 30);
  await expect(entry(page, "mine.zip")).toContainText("Sending 40%");
  await expect(entry(page, "coming.zip")).toContainText("Receiving 30%");
  await sofiaIs("offline");
  await expect(entry(page, "mine.zip")).toContainText("Waiting for Sofía's computer");
  await expect(entry(page, "coming.zip")).toContainText("Waiting for Sofía's computer");
  await sofiaIs("direct");
  await progress(mine.id, 50);
  await page.clock.fastForward(12_000);
  await expect(entry(page, "mine.zip")).toContainText("Not on Sofía's computer yet");
});

test("vault_visit_keeps_a_half_written_message", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), pablo()], pick: ["/home/u/a.txt"] });
  const nav = page.getByRole("navigation");
  await nav.getByRole("button", { name: /Sofía/ }).click();
  await page.getByPlaceholder(/Message Sofía/).fill("so what I think is");
  await page.getByRole("button", { name: "Attach files" }).click();
  await expect(page.locator(".chips")).toContainText("a.txt");
  await page.getByRole("button", { name: "Shared files" }).click();
  await expect(page.getByRole("heading", { name: "Vault" })).toBeVisible();
  await nav.getByRole("button", { name: /Pablo/ }).click();
  await expect(page.getByPlaceholder(/Message Pablo/)).toHaveValue("");
  await expect(page.locator(".chips")).toHaveCount(0);
  await nav.getByRole("button", { name: /Sofía/ }).click();
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("so what I think is");
  await expect(page.locator(".chips")).toContainText("a.txt");
  expect(await calls(page, "discard_staged")).toHaveLength(0);
  await page.getByPlaceholder(/Message Sofía/).press("Enter");
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("");
  // Sent: nothing comes back.
  await nav.getByRole("button", { name: /Pablo/ }).click();
  await nav.getByRole("button", { name: /Sofía/ }).click();
  await expect(page.getByPlaceholder(/Message Sofía/)).toHaveValue("");
  await expect(page.locator(".chips")).toHaveCount(0);
});

test("vault_removing_a_file_takes_all_its_versions", async ({ page }) => {
  const [b, a] = [item({ name: "secret.txt", mine: true, state: "local" }), item({ name: "secret.txt", mine: true, state: "local" })];
  await withVault(page, [b, a]);
  await entry(page, "secret.txt").getByRole("button", { name: "Remove", exact: true }).click();
  await expect(page.getByRole("dialog")).toContainText("Its two versions are taken out");
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  // One old version can go by itself.
  await entry(page, "secret.txt").getByRole("button", { name: "1 older version" }).click();
  await page.getByRole("list", { name: "Older versions of secret.txt" }).getByRole("button", { name: "Remove" }).click();
  await expect(page.getByRole("dialog", { name: "Remove this version of secret.txt?" })).toBeVisible();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  await entry(page, "secret.txt").getByRole("button", { name: "Remove", exact: true }).first().click();
  await page.getByRole("dialog").getByRole("button", { name: "Remove", exact: true }).click();
  await expect(entry(page, "secret.txt")).toHaveCount(0);
  expect((await calls(page, "vault_remove")).map((c) => c.args.ids)).toEqual([[b.id, a.id]]);
});

test("vault_saving_part_of_a_folder_says_so", async ({ page }) => {
  const old = item({ folder: "Map", name: "b.txt", ts: 5 });
  const a = item({ folder: "Map", name: "a.txt" });
  await withVault(page, [a, item({ folder: "Map", name: "b.txt", state: "fetching" }), old, item({ folder: "Map", name: "c.txt", state: "waiting" })]);
  await entry(page, "Map").getByRole("button", { name: "Save folder to Downloads" }).click();
  // The newest that's here of each.
  expect((await calls(page, "vault_save"))[0].args.ids).toEqual([a.id, old.id]);
  await expect(page.getByRole("status")).toContainText("Saved 2 of 3 files. 1 isn't here yet, and 1 is an older version.");
});

test("leaving_while_a_message_is_sent_loses_and_repeats_nothing", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), pablo()], pick: ["/home/u/a.txt"], delay: { send: 400 } });
  const nav = page.getByRole("navigation");
  const box = page.getByPlaceholder(/Message Sofía/);
  await nav.getByRole("button", { name: /Sofía/ }).click();
  await page.getByRole("button", { name: "Attach files" }).click();
  await expect(page.locator(".chips")).toContainText("a.txt");
  await box.fill("here");
  await box.press("Enter");
  await nav.getByRole("button", { name: /Pablo/ }).click();
  await nav.getByRole("button", { name: /Sofía/ }).click();
  await expect(box).toHaveValue("");
  await expect(page.locator(".chips")).toHaveCount(0);
  await expect(page.locator(".msg").last()).toContainText("here");
});

// ---- Group chats ----
const GROUP = "dd".repeat(32);
const ME_KEY = "11".repeat(32);
const pabloOff = { ...sofia("offline"), key: PABLO_KEY, name: "Pablo", code: "yakluu:pablo-code" };
const person = (key: string, name: string, more = {}) => ({ key, name, avatar_b64: null, state: "direct", me: false, owner: false, code: null, ...more });
/** Marco (me), Sofía and Pablo. */
const team = (more = {}) => ({
  id: GROUP, name: "Map team", past: [], mine: true, active: true, kept: 3, unread: 0,
  members: [person(ME_KEY, "Marco", { me: true, owner: true }), person(SOFIA_KEY, "Sofía"), person(PABLO_KEY, "Pablo", { state: "offline" })],
  ...more,
});
const said = (n: number, from: string | null, body: string, more = {}) => ({
  id: n.toString(16).padStart(32, "0"), contact: GROUP, from_me: !from, from, ts: Date.now() - 600_000 + n * 1000, body, reply_to: null,
  edited: false, pinned: false, status: from ? "received" : "delivered", reactions: [], attachments: [], waiting_for: [], ...more,
});
const inGroup = (g = {}, cfg = {}) => ({ first_run: false, contacts: [sofia(), pabloOff], groups: [team(g)], ...cfg });
const openGroup = (page: Page) => page.getByRole("navigation").getByRole("button", { name: /Map team/ }).click();

test("group_new", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia(), pabloOff] });
  await page.getByRole("button", { name: "New group" }).click();
  const dlg = page.getByRole("dialog", { name: "New group" });
  const create = dlg.getByRole("button", { name: "Create group" });
  await dlg.getByLabel("Name").fill("Map team");
  await expect(create).toBeDisabled();
  await dlg.getByLabel("Sofía").check();
  await dlg.getByLabel("Pablo").check();
  await shot(page, "group-new");
  await create.click();
  await expect(dlg).toBeHidden();
  expect((await calls(page, "group_create"))[0].args).toEqual({ name: "Map team", members: [SOFIA_KEY, PABLO_KEY] });
  const box = page.getByPlaceholder("Message Map team…");
  await box.fill("hola a todos");
  await box.press("Enter");
  await expect(page.getByRole("listitem").filter({ hasText: "hola a todos" })).toBeVisible();
  expect((await calls(page, "send"))[0].args.contact).toBe("ee".repeat(32));
  // Only once in the list, though the answer and the event both brought it.
  await expect(page.getByRole("navigation").getByRole("button", { name: /Map team/ })).toHaveCount(1);
});

test("group_needs_a_contact", async ({ page }) => {
  await open(page, { first_run: false, contacts: [] });
  await expect(page.getByRole("button", { name: "New group" })).toHaveCount(0);
});

test("group_chat_says_who", async ({ page }) => {
  await open(page, inGroup({}, { messages: { [GROUP]: [
    said(1, SOFIA_KEY, "one"),
    said(2, SOFIA_KEY, "two"),
    said(3, PABLO_KEY, "three", { reactions: [{ emoji: "👍", mine: false, who: SOFIA_KEY }, { emoji: "👍", mine: true }] }),
    said(4, null, "four", { status: "waiting", waiting_for: [PABLO_KEY] }),
    said(5, PABLO_KEY, "five"),
  ] } }));
  await expect(page.getByRole("navigation").getByRole("button", { name: /Map team/ })).toContainText("Pablo: five");
  await openGroup(page);
  const m = (t: string) => page.getByRole("listitem").filter({ hasText: t });
  await expect(m("one").locator(".author")).toHaveText("Sofía");
  await expect(m("two").locator(".author")).toHaveCount(0); // Still her.
  await expect(m("three").locator(".author")).toHaveText("Pablo");
  await expect(m("four").locator(".author")).toHaveCount(0);
  await expect(m("three").getByRole("button", { name: /👍/ })).toHaveAttribute("title", /Sofía and you/);
  await expect(m("four")).toContainText("waiting for Pablo");
  await expect(page.locator("header")).toContainText("3 people");
  // Calls and the vault are between two people.
  await expect(page.locator("header").getByRole("button", { name: "Call" })).toHaveCount(0);
  await expect(page.locator("header").getByRole("button", { name: "Shared files" })).toHaveCount(0);
  await shot(page, "group-chat");
  await m("four").hover();
  await m("four").getByRole("button", { name: "More" }).click();
  await page.getByRole("menuitem", { name: "Delete message" }).click();
  await expect(page.getByRole("dialog")).toContainText("everyone in the group");
});

test("group_owner_manages", async ({ page }) => {
  await open(page, inGroup({ members: team().members.slice(0, 2), past: [person(PABLO_KEY, "Pablo")] }));
  await openGroup(page);
  await page.getByRole("button", { name: "People in the group" }).click();
  const dlg = page.getByRole("dialog", { name: "Map team" });
  await expect(dlg.getByRole("listitem")).toHaveCount(2);
  await dlg.getByRole("button", { name: "Add Pablo" }).click();
  await expect(dlg.getByRole("listitem")).toHaveCount(3);
  await shot(page, "group-panel");
  await dlg.getByRole("button", { name: "Remove Sofía" }).click();
  expect(await calls(page, "group_remove")).toHaveLength(0); // Asks first.
  await dlg.getByRole("button", { name: "Remove", exact: true }).click();
  await expect(dlg.getByRole("listitem")).toHaveCount(2);
  expect((await calls(page, "group_remove"))[0].args).toEqual({ id: GROUP, member: SOFIA_KEY });
  await dlg.getByLabel("Name").fill("Lobby team");
  await dlg.getByRole("button", { name: "Rename" }).click();
  await expect(page.getByRole("dialog", { name: "Lobby team" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("header")).toContainText("Lobby team");
});

test("group_member_can_only_leave", async ({ page }) => {
  const [me, s, p] = team().members;
  const members = [{ ...s, owner: true }, { ...me, owner: false }, { ...p, code: "yakluu:pablo-code" }];
  await open(page, inGroup({ mine: false, members }, { contacts: [sofia()], messages: { [GROUP]: [said(1, PABLO_KEY, "one")] } }));
  await openGroup(page);
  await page.getByRole("button", { name: "People in the group" }).click();
  const dlg = page.getByRole("dialog", { name: "Map team" });
  await expect(dlg.getByRole("button", { name: /Rename|^Add Pablo$|Remove/ })).toHaveCount(0);
  // Someone I only know from here can become a contact.
  await dlg.getByRole("button", { name: "Add Pablo as a contact" }).click();
  await expect(page.getByLabel("Their code")).toHaveValue("yakluu:pablo-code");
  await page.keyboard.press("Escape");

  await page.getByRole("button", { name: "People in the group" }).click();
  await dlg.getByRole("button", { name: "Leave group" }).click();
  expect(await calls(page, "group_leave")).toHaveLength(0);
  await dlg.getByRole("button", { name: "Leave", exact: true }).click();
  await expect(dlg).toBeHidden();
  await expect(page.getByText("You're not in this group any more.")).toBeVisible();
  await expect(page.getByPlaceholder(/Message Map team/)).toHaveCount(0);
  await expect(page.getByRole("listitem").filter({ hasText: "one" })).toBeVisible();
  await expect(page.locator("header")).not.toContainText("online"); // I can't know any more.
  await shot(page, "group-left");
  // Only what still works is offered.
  await page.getByRole("listitem").filter({ hasText: "one" }).click({ button: "right" });
  await expect(page.getByRole("menuitem")).toHaveText([/Copy text/]);
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Delete this chat" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByRole("navigation").getByRole("button", { name: /Map team/ })).toHaveCount(0);
  expect((await calls(page, "group_hide"))[0].args).toEqual({ id: GROUP });
});

test("group_arrives_by_itself", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia()] });
  await page.evaluate((group) => (window as any).__mock.emit("ui-event", { type: "group", group }), team({ mine: false }));
  await openGroup(page);
  // Who's on changes as it happens, also for people who aren't my contacts.
  await expect(page.locator("header")).toContainText("3 people · 1 other online");
  await page.evaluate((contact) => (window as any).__mock.emit("ui-event", { type: "connection", contact, state: "direct" }), PABLO_KEY);
  await expect(page.locator("header")).toContainText("3 people · 2 others online");
});

// ---- Speed ----
test("long_chat_draws_only_what_is_near", async ({ page }) => {
  const many = Array.from({ length: 300 }, (_, i) => ({
    id: (i + 0x9000).toString(16).padStart(32, "0"), contact: SOFIA_KEY, from_me: false, ts: Date.now() - (300 - i) * 1000, body: `line ${i}.`,
    reply_to: null, edited: false, pinned: i === 5, status: "received", reactions: [], attachments: [],
  }));
  await open(page, { first_run: false, contacts: [sofia()], messages: { [SOFIA_KEY]: many } });
  const drawn = page.locator(".msg");
  const list = page.locator(".msgs");
  const line = (n: number) => drawn.filter({ hasText: `line ${n}.` });
  await expect(line(299)).toBeInViewport();
  expect(await drawn.count()).toBeLessThanOrEqual(60);

  // Scrolling up reaches the first message, and what's on screen never jumps.
  for (let i = 0; i < 40 && !(await line(0).count()); i++) {
    await list.evaluate((e) => (e.scrollTop = 30));
    const seen = await page.evaluate(() => {
      const top = document.querySelector(".msgs")!.getBoundingClientRect().top;
      const el = [...document.querySelectorAll<HTMLElement>(".msg")].find((x) => x.getBoundingClientRect().top >= top + 60)!;
      return { id: el.dataset.id!, y: el.getBoundingClientRect().top };
    });
    await page.waitForTimeout(80);
    const y = await page.evaluate((id) => document.querySelector(`[data-id="${id}"]`)!.getBoundingClientRect().top, seen.id);
    expect(Math.abs(y - seen.y)).toBeLessThan(3);
  }
  await expect(line(0)).toHaveCount(1);

  // A message arriving while reading old ones moves nothing.
  const at = await list.evaluate((e) => e.scrollTop);
  await page.evaluate((c) => (window as any).__mock.receive(c, "while reading"), SOFIA_KEY);
  await expect(page.getByRole("button", { name: /New message/ })).toBeVisible();
  expect(await list.evaluate((e) => e.scrollTop)).toBe(at);

  // Back at the newest, the old ones are let go again.
  await page.getByRole("button", { name: /New message/ }).click();
  await expect(drawn.filter({ hasText: "while reading" })).toBeInViewport();
  await expect.poll(() => drawn.count()).toBeLessThanOrEqual(60);

  // A pin far back is drawn when it's jumped to.
  await page.getByRole("button", { name: "Pinned messages" }).click();
  await page.getByTitle("Jump to message").click();
  await expect(line(5)).toBeInViewport();
});

// ---- Finding files ----
const fileMsg = (n: number, name: string, more = {}, body = "") => {
  const kind = /\.(png|jpg)$/.test(name) ? "image" : "file";
  return {
    id: (0xa000 + n).toString(16).padStart(32, "0"), contact: SOFIA_KEY, from_me: n % 2 === 0, ts: Date.now() - 86400_000 + n * 1000, body,
    reply_to: null, edited: false, pinned: false, status: n % 2 ? "received" : "delivered", reactions: [],
    attachments: [{ id: (0xb000 + n).toString(16).padStart(32, "0"), name, mime: kind === "image" ? "image/png" : "application/pdf", size: 2048,
      kind, state: "done", has_thumb: false, width: null, height: null, duration_ms: null, ...more }],
  };
};

test("files_are_easy_to_find", async ({ page }) => {
  const list = [
    fileMsg(1, "Lobby Plan.pdf"),
    fileMsg(2, "IMG_1.png", {}, "the new lobby"),
    ...Array.from({ length: 200 }, (_, i) => ({ ...fileMsg(10 + i, "x"), attachments: [], body: `chat ${i}.` })),
    fileMsg(300, "budget.pdf"),
  ];
  await open(page, { first_run: false, contacts: [sofia()], messages: { [SOFIA_KEY]: list } });
  await page.getByRole("button", { name: "Files in this chat" }).click();
  const panel = page.getByRole("dialog", { name: "Files in this chat" });
  const rows = panel.getByRole("listitem");
  await expect(rows).toHaveCount(3);
  await expect(rows.first()).toContainText("budget.pdf");
  await expect(rows.nth(1)).toContainText("Marco"); // Who sent it.
  await expect(rows.nth(2)).toContainText("Sofía");
  await shot(page, "files-panel");

  await panel.getByRole("button", { name: "Photos & videos" }).click();
  await expect(rows).toHaveCount(1);
  await panel.getByRole("button", { name: "Files", exact: true }).click();
  await expect(rows).toHaveCount(2);
  await panel.getByRole("button", { name: "All" }).click();
  // Found by its name, or by what was said with it.
  await panel.getByPlaceholder("Search files").fill("LOBBY");
  await expect(rows).toHaveCount(2);
  await panel.getByPlaceholder("Search files").fill("zzz");
  await expect(panel).toContainText("No files match");
  await panel.getByPlaceholder("Search files").fill("plan");
  await rows.getByRole("button", { name: "Save Lobby Plan.pdf" }).click();
  expect(await calls(page, "save_attachment")).toHaveLength(1);

  // Straight to where it was sent, however long ago.
  await rows.getByRole("button", { name: /Show Lobby Plan.pdf in the chat/ }).click();
  await expect(panel).toBeHidden();
  await expect(page.locator(".msg").filter({ hasText: "Lobby Plan.pdf" })).toBeInViewport();
});

test("files_panel_pages_and_keeps_up", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia()], messages: { [SOFIA_KEY]: Array.from({ length: 130 }, (_, i) => fileMsg(i, `part ${i}.pdf`)) } });
  await page.getByRole("button", { name: "Files in this chat" }).click();
  const panel = page.getByRole("dialog", { name: "Files in this chat" });
  const rows = panel.getByRole("listitem");
  await expect(rows).toHaveCount(60);
  for (const n of [120, 130]) {
    await panel.locator(".list").evaluate((e) => (e.scrollTop = e.scrollHeight));
    await expect(rows).toHaveCount(n);
  }
  // One that arrives now shows up, and the rest stay.
  await page.evaluate(([c, a]) => (window as any).__mock.receiveMedia(c, a), [SOFIA_KEY, fileMsg(900, "fresh.pdf").attachments] as const);
  await expect(rows).toHaveCount(131);
  await expect(rows.first()).toContainText("fresh.pdf");
  await page.keyboard.press("Escape");
  await expect(panel).toBeHidden();
});

test("files_dont_count_as_kept_messages", async ({ page }) => {
  await withSofia(page);
  await expect(page.locator(".kept")).toHaveText("412 / 1000 messages kept · pinned and files don't count");
  await page.evaluate(([c, a]) => (window as any).__mock.receiveMedia(c, a), [SOFIA_KEY, fileMsg(1, "plan.pdf").attachments] as const);
  await expect(page.locator(".msg").filter({ hasText: "plan.pdf" })).toBeVisible();
  await expect(page.locator(".kept")).toContainText("412 /");
  await page.evaluate((c) => (window as any).__mock.receive(c, "hi"), SOFIA_KEY);
  await expect(page.locator(".kept")).toContainText("413 /");
});

// ---- Live folders ----
const liveRow = (more = {}) => ({
  id: (++vaultN).toString(16).padStart(32, "d"), contact: SOFIA_KEY, mine: false, name: "Lobby", can_edit: false, root: null as string | null,
  ts: Date.now() - 1000, problem: null as string | null, left_out: [] as string[], waiting: 0,
  stuck: [] as string[], held: false, ended: false, ...more,
});
const pickFolder = (page: Page, path: string | null) => page.evaluate((p) => (window as any).__mock.setPick(p), path);

test("live_folder_is_shared_with_a_permission_each", async ({ page }) => {
  await withVault(page, []);
  await pickFolder(page, "/home/u/games/huge");
  await page.getByRole("button", { name: "Link a folder" }).first().click();
  let dlg = page.getByRole("dialog", { name: "Share huge live" });
  await expect(dlg.getByRole("button", { name: "Share", exact: true })).toBeDisabled(); // Nobody picked.
  await dlg.getByRole("checkbox", { name: "Sofía" }).check();
  await dlg.getByRole("button", { name: "Share", exact: true }).click();
  await expect(dlg.getByRole("alert")).toContainText("more than 1000 files");
  await page.keyboard.press("Escape");
  await expect(dlg).toBeHidden();

  await pickFolder(page, "/home/u/games/Lobby");
  await page.getByRole("button", { name: "Link a folder" }).first().click();
  dlg = page.getByRole("dialog", { name: "Share Lobby live" });
  await dlg.getByRole("checkbox", { name: "Sofía" }).check();
  await dlg.getByRole("checkbox", { name: "Pablo" }).check();
  await dlg.getByRole("combobox", { name: "Sofía can" }).selectOption({ label: "Can edit" });
  await shot(page, "live_share");
  await dlg.getByRole("button", { name: "Share", exact: true }).click();
  await expect(dlg).toBeHidden();
  expect((await calls(page, "live_share"))[1].args).toEqual({ path: "/home/u/games/Lobby", people: [[SOFIA_KEY, true], [PABLO_KEY, false]] });

  // One folder, one card, everyone it's shared with on it.
  const card = page.getByRole("listitem", { name: "Live folder Lobby" });
  await expect(card).toHaveCount(1);
  await expect(card).toContainText("/home/u/games/Lobby");
  await shot(page, "live_mine");
  await card.getByRole("combobox", { name: "Pablo can" }).selectOption({ label: "Can edit" });
  expect((await calls(page, "live_edit"))[0].args).toMatchObject({ canEdit: true });
  await card.getByRole("button", { name: "Open folder" }).click();
  expect(await calls(page, "live_open")).toHaveLength(1);
  await card.getByRole("button", { name: "Stop sharing with Pablo" }).click();
  const ask = page.getByRole("dialog", { name: "Stop sharing Lobby with Pablo?" });
  await expect(ask).toContainText("Nothing is deleted");
  await ask.getByRole("button", { name: "Stop sharing" }).click();
  await expect(card.getByRole("combobox")).toHaveCount(1);
});

test("live_folder_of_theirs_is_browsed_or_kept", async ({ page }) => {
  const l = liveRow();
  const inside = { folder: "Lobby", live: l.id };
  const [a, old, sub, loose] = [
    item({ ...inside, name: "map.rbxl" }), item({ ...inside, name: "map.rbxl" }),
    item({ ...inside, name: "main.luau", folder: "Lobby/src" }), item({ name: "loose.txt" }),
  ];
  await withVault(page, [a, old, sub, loose], { live: [l] });
  const card = page.getByRole("listitem", { name: "Live folder Lobby" });
  await expect(card).toContainText("From Sofía");
  await expect(card).toContainText("You can view");
  await expect(card).toContainText("2 files");
  // Its files are in it, and nowhere else.
  await expect(page.locator(".rows > .entry")).toHaveCount(2);
  await card.getByRole("button", { name: /^Show the files/ }).click();
  await expect(card.getByRole("listitem", { name: "map.rbxl" })).toContainText("1 older version");
  await shot(page, "live_theirs");
  await card.getByRole("listitem", { name: "main.luau" }).getByRole("button", { name: "Save to Downloads" }).click();
  expect((await calls(page, "vault_save"))[0].args.ids).toEqual([sub.id]);

  await pickFolder(page, "/home/u/full");
  await card.getByRole("button", { name: "Keep on this computer" }).click();
  await expect(page.getByRole("alert")).toContainText("Couldn't make a folder there");
  await pickFolder(page, "/home/u/work");
  await card.getByRole("button", { name: "Keep on this computer" }).click();
  await expect(card).toContainText("/home/u/work/Lobby");
  await card.getByRole("button", { name: "Stop keeping it here" }).click();
  const ask = page.getByRole("dialog", { name: "Stop keeping Lobby here?" });
  await expect(ask).toContainText("Nothing is deleted");
  await ask.getByRole("button", { name: "Stop", exact: true }).click();
  await expect(card.getByRole("button", { name: "Keep on this computer" })).toBeVisible();
});

test("live_folder_says_whats_wrong", async ({ page }) => {
  await withVault(page, [], {
    live: [
      liveRow({ mine: true, name: "Gone", root: "/usb/Gone", problem: "The folder isn't there. Was it moved, or is its disk unplugged?" }),
      liveRow({ name: "Some", root: "/home/u/Some", can_edit: true, waiting: 2, left_out: ["a:b.txt", "big.mov", "link"] }),
    ],
  });
  await expect(page.getByRole("listitem", { name: "Live folder Gone" })).toContainText("The folder isn't there");
  const some = page.getByRole("listitem", { name: "Live folder Some" });
  await expect(some).toContainText("2 changes on their way");
  await expect(some).toContainText("3 files can't be shared");
  await expect(some.getByText("3 files can't be shared")).toHaveAttribute("title", /a:b\.txt/);
  await shot(page, "live_problems");
});

test("live_folder_asks_before_sending_what_i_did_as_a_viewer", async ({ page }) => {
  await withVault(page, [], { live: [liveRow({ root: "/home/u/Lobby", can_edit: true, held: true })] });
  const card = page.getByRole("listitem", { name: "Live folder Lobby" });
  await expect(card).toContainText("Sofía lets you edit now");
  await expect(card).toContainText("stays on this computer until you send it");
  await expect(card).not.toContainText("happens in Sofía's folder too");
  await shot(page, "live_held");
  await card.getByRole("button", { name: "Send my changes" }).click();
  expect(await calls(page, "live_release")).toHaveLength(1);
  await expect(card).not.toContainText("lets you edit now");
  // From here on deleting something here deletes it there.
  await expect(card).toContainText("What you change or delete here happens in Sofía's folder too");
});

test("live_folder_gets_files_that_dont_come_by_themselves", async ({ page }) => {
  const stuck = ["a".repeat(32), "b".repeat(32)];
  await withVault(page, [], { live: [liveRow({ root: "/home/u/Lobby", stuck })] });
  const card = page.getByRole("listitem", { name: "Live folder Lobby" });
  await expect(card).toContainText("2 files didn't come by themselves");
  await expect(card).not.toContainText("on their way");
  await card.getByRole("button", { name: "Download 2 files" }).click();
  expect((await calls(page, "vault_download")).map((c) => c.args.id)).toEqual(stuck);
});

test("live_folder_says_when_its_no_longer_shared", async ({ page }) => {
  await withVault(page, [], { live: [liveRow({ root: "/home/u/Lobby", can_edit: true, ended: true })] });
  const card = page.getByRole("listitem", { name: "Live folder Lobby" });
  await expect(card).toContainText("Sofía stopped sharing this folder");
  await expect(card).toContainText("is still here, but no longer kept up to date");
  await expect(card).not.toContainText("You can edit");
  await expect(card.getByText("Live", { exact: true })).toHaveCount(0);
  await shot(page, "live_ended");
  await card.getByRole("button", { name: "Got it" }).click();
  await expect(card).toHaveCount(0);
});

test("live_folder_is_news_once", async ({ page }) => {
  await withVault(page, []);
  await page.getByRole("button", { name: /Sofía/ }).first().click();
  const l = liveRow({ ts: Date.now() });
  await page.evaluate((l) => (window as any).__mock.liveArrives(l), l);
  await expect(page.locator(".callline")).toContainText("Sofía shared the folder Lobby with you");
  await expect(page.locator(".callline")).not.toContainText("file");
  await page.getByRole("button", { name: "Vault, 1 new" }).click();
  await expect(page.getByRole("listitem", { name: "Live folder Lobby" })).toContainText("New");
  await page.getByRole("button", { name: /Sofía/ }).first().click();
  await expect(page.getByRole("button", { name: "Vault", exact: true })).toBeVisible();
});

// ---- Full disks ----
test("a_full_disk_says_what_waits_and_goes_away", async ({ page }) => {
  const [i, big] = [item({ state: "waiting", name: "map.rbxl" }), item({ state: "waiting", name: "big.mov" })];
  await withVault(page, [i, big]);
  const banner = page.getByRole("alert").filter({ hasText: "Your disk is almost full" });
  await expect(banner).toHaveCount(0);
  await page.evaluate((id) => (window as any).__mock.diskIs({ waiting: [id, "f".repeat(32)], bytes: 1.5 * 1024 ** 3 }), i.id);
  await expect(banner).toContainText("2 files (1.5 GB) are waiting. They come by themselves once there's space.");
  await expect(page.getByRole("listitem", { name: "map.rbxl" })).toContainText("Waiting for space on your disk");
  await expect(page.getByRole("listitem", { name: "big.mov" })).toContainText("Not downloaded");
  await shot(page, "disk_mine");
  await banner.getByRole("button", { name: "Try again" }).click();
  expect(await calls(page, "disk_retry")).toHaveLength(1);
  await page.evaluate(() => (window as any).__mock.diskIs({}));
  await expect(banner).toHaveCount(0);
});

test("the_sender_sees_that_their_disk_is_full", async ({ page }) => {
  await withVault(page, [item({ mine: true, state: "local", delivered: false, name: "map.rbxl" })], { disk: { waiting: [], bytes: 0, full: [SOFIA_KEY] } });
  await expect(page.getByRole("listitem", { name: "map.rbxl" })).toContainText("Waiting: Sofía's disk is full");
  await page.getByRole("button", { name: /Sofía/ }).first().click();
  const note = page.getByText("Sofía's disk is almost full. Files you send wait until there's space.");
  await expect(note).toBeVisible();
  await shot(page, "disk_theirs");
  await page.evaluate(() => (window as any).__mock.diskIs({}));
  await expect(note).toHaveCount(0);
});

// ---- The look of the chat ----
test("messages_in_a_row_are_grouped", async ({ page }) => {
  const at = (n: number, from_me: boolean, body: string, min: number, more = {}) =>
    said(n, from_me ? null : SOFIA_KEY, body, { contact: SOFIA_KEY, from: null, ts: Date.now() - 3_600_000 + min * 60_000, ...more });
  await open(page, { first_run: false, contacts: [sofia()], messages: { [SOFIA_KEY]: [
    at(1, false, "uno", 0), at(2, false, "dos", 1), at(3, false, "tres", 2, { edited: true }), at(4, false, "cuatro", 3),
    at(5, false, "mucho después", 20),
    at(6, true, "mine", 21, { status: "delivered" }), at(7, true, "not there yet", 21, { status: "waiting" }), at(8, true, "last", 21, { status: "waiting" }),
  ] } });
  await page.getByRole("navigation").getByRole("button", { name: /Sofía/ }).click();
  const m = (t: string) => page.locator(".msg", { hasText: t });
  // One picture and one time for a run; a longer pause starts a new one.
  for (const [t, avatar, time] of [["uno", 1, 0], ["dos", 0, 0], ["tres", 0, 1], ["cuatro", 0, 1], ["mucho", 1, 1], ["mine", 0, 0], ["not there", 0, 1], ["last", 0, 1]] as const) {
    await expect(m(t).locator(".av"), t).toHaveCount(avatar);
    await expect(m(t).locator(".meta"), t).toHaveCount(time);
  }
  const top = async (t: string) => (await m(t).locator(".bub").boundingBox())!;
  const [a, b, c, d] = [await top("uno"), await top("dos"), await top("cuatro"), await top("mucho")];
  expect(a.x).toBe(b.x);
  expect(b.y - a.y - a.height).toBeLessThan(d.y - c.y - c.height);
  // The time is still a hover away.
  await expect(m("dos").locator(".bub")).toHaveAttribute("title", /\d:\d\d/);
  await shot(page, "chat_grouped");
});

test("the_list_says_when_the_last_message_came", async ({ page }) => {
  const last = (ts: number) => ({ [SOFIA_KEY]: [said(1, SOFIA_KEY, "hola", { contact: SOFIA_KEY, from: null, ts })] });
  await open(page, { first_run: false, contacts: [sofia()], messages: last(Date.now() - 26 * 3_600_000) });
  const row = page.getByRole("navigation").getByRole("button", { name: /Sofía/ });
  await expect(row.locator("time")).toHaveText(/Yesterday|day$/);
  await page.evaluate((k) => (window as any).__mock.receive(k, "ahora"), SOFIA_KEY);
  await expect(row.locator("time")).toHaveText(/\d:\d\d/);
});

test("vault_header_fits_the_smallest_window", async ({ page }) => {
  await page.setViewportSize({ width: 720, height: 480 });
  await withVault(page, [item({ name: "a.txt" })]);
  const title = (await page.locator(".vault .title, .vault h1").first().boundingBox())!;
  const search = (await page.getByPlaceholder("Search").boundingBox())!;
  const apart = search.y >= title.y + title.height || search.x >= title.x + title.width;
  expect(apart).toBe(true);
  expect(search.width).toBeGreaterThan(120);
  const add = (await page.getByRole("button", { name: "Add files" }).first().boundingBox())!;
  expect(add.x + add.width).toBeLessThanOrEqual(720);
  await shot(page, "vault_small");
});

// Found by a cold read of the code.

/** From now on `cmd` takes `ms` and then goes wrong. */
const breaks = (page: Page, cmd: string, ms: number) =>
  page.evaluate(([cmd, ms]) => {
    const m = (window as any).__mock;
    m.delay[cmd] = ms;
    m.broken[cmd] = "The disk is full.";
  }, [cmd, ms] as const);

test("a message that couldn't be sent stays, with what was typed meanwhile", async ({ page }) => {
  await withSofia(page);
  await breaks(page, "send", 300);
  await sendText(page, "the first one");
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.pressSequentially("and more");
  await expect(page.getByText("The disk is full.")).toBeVisible();
  await expect(box).toHaveValue("the first one\nand more");
});

test("a message that couldn't be sent is there after looking at another chat", async ({ page }) => {
  const pablo = { ...sofia(), key: "cc".repeat(32), name: "Pablo" };
  await open(page, { first_run: false, contacts: [sofia(), pablo] });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await breaks(page, "send", 600);
  await sendText(page, "keep me");
  await page.getByRole("button", { name: /Pablo/ }).click();
  await expect(page.getByPlaceholder(/Message Pablo/)).toBeVisible();
  await page.getByRole("button", { name: /Sofía/ }).first().click();
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.fill("newer");
  await expect(box).toHaveValue("keep me\nnewer");
});

test("editing a message gives back what was being written", async ({ page }) => {
  await withSofia(page);
  await sendText(page, "helo");
  const box = page.getByPlaceholder(/Message Sofía/);
  await box.fill("half a thought");
  const edit = async () => {
    await page.locator(".msg").filter({ hasText: "helo" }).click({ button: "right" });
    await page.getByRole("menuitem", { name: "Edit message" }).click();
    await expect(box).toHaveValue("helo");
  };
  await edit();
  await page.keyboard.press("Escape");
  await expect(box).toHaveValue("half a thought");
  await edit();
  await box.fill("hello");
  await box.press("Enter");
  await expect(page.locator(".msg").filter({ hasText: "hello" })).toBeVisible();
  await expect(box).toHaveValue("half a thought");
});

test("deleting the newest message isn't a new message", async ({ page }) => {
  const messages = Array.from({ length: 60 }, (_, i) => ({
    id: (i + 1).toString(16).padStart(32, "0"), contact: SOFIA_KEY, from_me: false, ts: Date.now() - (60 - i) * 60_000, body: `message ${i}`,
    reply_to: null, edited: false, pinned: false, status: "received", reactions: [],
  }));
  await open(page, { first_run: false, contacts: [sofia()], messages: { [SOFIA_KEY]: messages } });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await expect(page.locator(".msg").last()).toContainText("message 59");
  await page.locator(".msg").last().hover();
  await page.mouse.wheel(0, -900);
  await page.waitForTimeout(300);
  const pill = page.getByRole("button", { name: /New message/ });
  await page.evaluate(([c, id]) => (window as any).__mock.emit("ui-event", { type: "message_removed", contact: c, id }), [SOFIA_KEY, messages[59].id]);
  await page.waitForTimeout(300);
  await expect(pill).toHaveCount(0);
  await page.evaluate((c) => (window as any).__mock.receive(c, "a real one"), SOFIA_KEY);
  await expect(pill).toBeVisible();
});

test("someone who updated can be called", async ({ page }) => {
  await open(page, { first_run: false, contacts: [sofia()], call_error: "Sofía needs to update YaKluu" });
  await page.getByRole("button", { name: /Sofía/ }).click();
  const btn = page.getByRole("button", { name: "Call", exact: true });
  await btn.click();
  await expect(btn).toBeDisabled();
  // Updating restarts it.
  for (const s of ["offline", "direct"]) await page.evaluate(([c, s]) => (window as any).__mock.connection(c, s), [SOFIA_KEY, s]);
  await expect(btn).toBeEnabled();
});

test("files dropped just before leaving a chat aren't kept", async ({ page }) => {
  const pablo = { ...sofia(), key: "cc".repeat(32), name: "Pablo" };
  await open(page, { first_run: false, contacts: [sofia(), pablo], delay: { attach_paths: 500 }, files: { "/x/a.txt": { size: 3 } } });
  await page.getByRole("button", { name: /Sofía/ }).click();
  await page.evaluate(() => {
    (window as any).__mock.setFile("/x/a.txt", { size: 3, kind: "file", mime: "text/plain" });
    (window as any).__mock.setPick(["/x/a.txt"]);
  });
  await page.getByRole("button", { name: "Attach files" }).click();
  await page.getByRole("button", { name: /Pablo/ }).click();
  await expect.poll(async () => (await calls(page, "discard_staged")).length).toBe(1);
});
