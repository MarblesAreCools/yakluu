// The phone web app (iPhone screen, touch), with a fake link to the computer.
import { test, expect, type Page } from "@playwright/test";
import { fileURLToPath } from "node:url";
import { PNG } from "pngjs";
import { recordWebm } from "./webm";

const MOCK = fileURLToPath(new URL("./mock-backend.js", import.meta.url));
const FAKE = fileURLToPath(new URL("./fake-client.js", import.meta.url));
const SOFIA_KEY = "aa".repeat(32);
const PABLO_KEY = "cc".repeat(32);
const CODE = "yakluu-pair:" + "A".repeat(60);

const contact = (key: string, name: string) => ({
  key, code: `yakluu:${name}`, name, avatar_b64: null, state: "direct",
  safety_number: "48213 90127 55309 11846", kept: 2,
});

function history(contact: string, n: number) {
  const start = Date.now() - n * 60_000;
  return Array.from({ length: n }, (_, i) => ({
    id: (i + 1).toString(16).padStart(32, "0").replace(/^0/, contact[0]),
    contact, from_me: i % 2 === 0, ts: start + i * 60_000, body: `message ${i}`,
    reply_to: null, edited: false, pinned: false, status: "delivered", reactions: [],
  }));
}

async function open(page: Page, { paired = true, cfg = {} }: { paired?: boolean; cfg?: Record<string, unknown> } = {}) {
  page.on("dialog", (d) => {
    throw new Error(`unexpected dialog: ${d.message()}`);
  });
  await page.addInitScript(
    ({ c, paired }) => {
      (window as any).__MOCK_CONFIG__ = c;
      if (paired) localStorage.setItem("yakluu.pairing", JSON.stringify({ secret: "11".repeat(32), computer: "22".repeat(32), vapid_public: "" }));
      else localStorage.clear();
    },
    { c: { first_run: false, ...cfg }, paired },
  );
  await page.addInitScript({ path: MOCK });
  await page.addInitScript({ path: FAKE });
  await page.goto("/");
}

const two = {
  contacts: [contact(SOFIA_KEY, "Sofía"), contact(PABLO_KEY, "Pablo")],
  messages: { [SOFIA_KEY]: history(SOFIA_KEY, 3), [PABLO_KEY]: history(PABLO_KEY, 2) },
};

test("phone_list_then_chat_and_back", async ({ page }) => {
  await open(page, { cfg: two });
  const list = page.getByRole("navigation");
  await expect(list.getByRole("button", { name: /Sofía/ })).toBeVisible();
  // Desktop-only: no adding contacts from the phone.
  await expect(page.getByRole("button", { name: "Add contact" })).toHaveCount(0);

  await list.getByRole("button", { name: /Sofía/ }).tap();
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  await expect(list).toBeHidden();
  const box = page.getByPlaceholder("Message Sofía…").boundingBox();
  expect((await box)!.width).toBeGreaterThan(200); // Beside the buttons.

  await page.getByRole("button", { name: "Back to chats" }).tap();
  await expect(list.getByRole("button", { name: /Pablo/ })).toBeVisible();
  await expect(page.getByPlaceholder("Message Sofía…")).toBeHidden();
});

test("long_press_opens_menu", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: history(SOFIA_KEY, 3) } } });
  const msg = page.locator(".msg").filter({ hasText: "message 1" });
  await expect(msg).toBeVisible();
  const r = (await msg.locator(".bub").boundingBox())!;
  const at = { clientX: r.x + 10, clientY: r.y + 10, pointerType: "touch", isPrimary: true, bubbles: true };
  const menu = page.getByRole("menu", { name: "Message actions" });

  // A quick tap does nothing.
  await msg.locator(".bub").dispatchEvent("pointerdown", at);
  await page.waitForTimeout(150);
  await msg.locator(".bub").dispatchEvent("pointerup", at);
  await page.waitForTimeout(500);
  await expect(menu).toHaveCount(0);

  // Holding, then sliding (scrolling) cancels.
  await msg.locator(".bub").dispatchEvent("pointerdown", at);
  await msg.locator(".bub").dispatchEvent("pointermove", { ...at, clientY: at.clientY + 30 });
  await page.waitForTimeout(600);
  await expect(menu).toHaveCount(0);

  // Holding still opens the menu.
  await msg.locator(".bub").dispatchEvent("pointerdown", at);
  await expect(menu).toBeVisible({ timeout: 2000 });
  await expect(menu.getByRole("menuitem", { name: /Copy text/ })).toBeVisible();
});

test("pair_screen_accepts_pasted_code", async ({ page }) => {
  await open(page, { paired: false, cfg: two });
  await expect(page.getByRole("heading", { name: "Pair with your computer" })).toBeVisible();
  const box = page.getByLabel("Or paste the code");

  await box.fill("hello there");
  await expect(page.getByRole("alert")).toContainText("isn't a YaKluu pairing code");
  await expect(page.getByRole("button", { name: "Pair", exact: true })).toHaveCount(0);

  await box.fill(CODE);
  await expect(page.getByText("2222 2222")).toBeVisible();
  await page.getByLabel("Name for this phone").fill("Test phone");
  await page.getByRole("button", { name: "Pair", exact: true }).tap();

  await expect(page.getByRole("navigation").getByRole("button", { name: /Sofía/ })).toBeVisible();
  const paired = await page.evaluate(() => (window as any).__fake.paired);
  expect(paired).toHaveLength(1);
  expect(paired[0].code).toBe(CODE);
  expect(paired[0].name).toBe("Test phone");
  expect(paired[0].secret).toMatch(/^[0-9a-f]{64}$/);
  expect(await page.evaluate(() => localStorage.getItem("yakluu.pairing"))).toContain("computer");
});

test("offline_banner_pauses_sending", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: history(SOFIA_KEY, 2) } } });
  const box = page.getByPlaceholder("Message Sofía…");
  await box.fill("hello");
  await expect(page.getByRole("button", { name: "Send" })).toBeEnabled();

  const since = new Date(2026, 11, 10, 9, 5).getTime();
  await page.evaluate((s) => (window as any).__fake.setState({ state: "offline", since_ms: s }), since);
  const banner = page.getByRole("status").filter({ hasText: "Your computer is offline since" });
  await expect(banner).toContainText("You can read what's loaded; sending is paused.");
  await expect(banner).toContainText("09:05");
  await expect(page.getByRole("button", { name: "Send" })).toBeDisabled();
  // What's loaded stays readable.
  await expect(page.getByRole("list").getByText("message 1")).toBeVisible();
  await page.keyboard.press("Enter");
  expect(await page.evaluate(() => (window as any).__mock.calls.filter((c: any) => c.cmd === "send").length)).toBe(0);

  // Back online: the banner goes, everything reloads, sending works.
  const before = await page.evaluate(() => (window as any).__mock.calls.filter((c: any) => c.cmd === "get_state").length);
  await page.evaluate(() => (window as any).__fake.setState({ state: "online" }));
  await expect(banner).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => (window as any).__mock.calls.filter((c: any) => c.cmd === "get_state").length)).toBe(before + 1);
  await page.getByRole("button", { name: "Send" }).tap();
  await expect(page.locator(".msg").filter({ hasText: "hello" })).toBeVisible();
});

test("an older game stays open after the connection was gone", async ({ page }) => {
  const list = history(SOFIA_KEY, 70).map((m) => ({ ...m, game: null as string | null }));
  const start = JSON.stringify({ g: "tictactoe", seed: 1, players: ["11".repeat(32), SOFIA_KEY], opt: {} });
  list[0] = { ...list[0], body: "🎮 A game", game: start };
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: list }, game_moves: { [list[0].id]: [{ who: "11".repeat(32), n: 0, data: start }] } } });
  const card = page.locator(".game").first();
  await expect(async () => {
    await page.locator(".msg").first().scrollIntoViewIfNeeded();
    await expect(card).toBeVisible({ timeout: 300 });
  }).toPass();
  await card.tap();
  await expect(page.locator(".view")).toBeVisible();
  await page.evaluate(() => (window as any).__fake.setState({ state: "offline", since_ms: Date.now() }));
  const states = () => page.evaluate(() => (window as any).__mock.calls.filter((c: any) => c.cmd === "get_state").length);
  const before = await states();
  await page.evaluate(() => (window as any).__fake.setState({ state: "online" }));
  await expect.poll(states).toBe(before + 1);
  await page.waitForTimeout(500);
  await expect(page.locator(".view")).toBeVisible();
});

test("unread_shared_between_desktop_and_phone", async ({ page }) => {
  await open(page, { cfg: two });
  const pablo = page.getByRole("navigation").getByRole("button", { name: /Pablo/ });
  await expect(pablo).toBeVisible();

  // A message arrives while the phone shows the list: counted by the computer.
  await page.evaluate((k) => (window as any).__mock.receive(k, "hola"), PABLO_KEY);
  await expect(pablo.getByLabel("1 unread")).toBeVisible();

  // Read on the computer (its window marks it read): the phone's count clears.
  await page.evaluate((k) => (window as any).__TAURI_INTERNALS__.invoke("mark_read", { contact: k }), PABLO_KEY);
  await expect(pablo.getByLabel(/unread/)).toHaveCount(0);

  // Opening the chat on the phone reads it on the computer too.
  await page.evaluate((k) => (window as any).__mock.receive(k, "otra"), PABLO_KEY);
  await expect(pablo.getByLabel("1 unread")).toBeVisible();
  await pablo.tap();
  await expect.poll(() =>
    page.evaluate((k) => (window as any).__mock.calls.some((c: any) => c.cmd === "mark_read" && c.args.contact === k), PABLO_KEY),
  ).toBe(true);
});

test("viewing_restored_after_reconnect", async ({ page }) => {
  await open(page, { cfg: two });
  await page.getByRole("navigation").getByRole("button", { name: /Sofía/ }).tap();
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  const viewing = () =>
    page.evaluate((k) => (window as any).__mock.calls.filter((c: any) => c.cmd === "set_viewing" && c.args.contact === k).length, SOFIA_KEY);
  await expect.poll(viewing).toBeGreaterThan(0);

  // The computer forgets what a phone shows when it drops; back online, the phone says again.
  await page.evaluate(() => (window as any).__fake.setState({ state: "offline", since_ms: Date.now() }));
  const before = await viewing();
  await page.evaluate(() => (window as any).__fake.setState({ state: "online" }));
  await expect.poll(viewing).toBe(before + 1);
});

test("computer_needs_update_keeps_pairing", async ({ page }) => {
  await open(page, { cfg: two });
  await expect(page.getByRole("navigation").getByRole("button", { name: /Sofía/ })).toBeVisible();
  const reason = "YaKluu on your computer and on this phone are different versions.";
  await page.evaluate((r) => (window as any).__fake.setState({ state: "waiting", reason: r }), reason);
  await expect(page.getByRole("status").filter({ hasText: reason })).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem("yakluu.pairing"))).not.toBeNull();
  await expect(page.getByRole("heading", { name: /Pair/ })).toHaveCount(0);

  // Updated: back online, banner gone, everything reloads.
  await page.evaluate(() => (window as any).__fake.setState({ state: "online" }));
  await expect(page.getByRole("status").filter({ hasText: reason })).toHaveCount(0);
});

test("phone_picker_fits_and_reacts", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: history(SOFIA_KEY, 3) } } });
  const vw = page.viewportSize()!;
  const inside = async (loc: ReturnType<Page["locator"]>) => {
    const b = (await loc.boundingBox())!;
    expect(b.x).toBeGreaterThanOrEqual(0);
    expect(b.y).toBeGreaterThanOrEqual(0);
    expect(b.x + b.width).toBeLessThanOrEqual(vw.width);
    expect(b.y + b.height).toBeLessThanOrEqual(vw.height);
  };
  // Composer picker fits and a tap outside closes it.
  await page.getByRole("button", { name: "Emoji", exact: true }).tap();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await expect(picker).toBeVisible();
  await inside(picker);
  await picker.getByRole("button", { name: "grinning face", exact: true }).tap();
  await expect(page.getByPlaceholder("Message Sofía…")).toHaveValue("😀");
  await page.getByRole("list").tap({ position: { x: 10, y: 10 } });
  await expect(picker).toBeHidden();

  // Hold a message → More reactions → pick.
  const msg = page.locator(".msg", { hasText: "message 1" });
  const b = (await msg.locator(".bub").boundingBox())!;
  await msg.locator(".bub").dispatchEvent("pointerdown", { pointerType: "touch", isPrimary: true, bubbles: true, clientX: b.x + 10, clientY: b.y + 10 });
  await page.getByRole("menu").getByRole("button", { name: "More reactions" }).tap();
  await expect(picker).toBeVisible();
  await inside(picker);
  await picker.getByRole("button", { name: "Animals & Nature" }).tap();
  await picker.getByRole("button", { name: "dog face", exact: true }).tap();
  await expect(msg.locator(".react")).toHaveText("🐶 1");
});

// ---- Photos and videos on the phone ------------------------------------------------

const phoneCalls = (page: Page, cmd: string) =>
  page.evaluate((c) => (window as any).__mock.calls.filter((x: any) => x.cmd === c), cmd);

test("phone_sends_photo_and_sees_it", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: [] } } });
  // Her only chat opens by itself.
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  const png = new PNG({ width: 40, height: 30 });
  png.data.fill(180);
  // The 📎 button opens the iOS picker: photos and videos.
  const input = page.locator('input[type="file"]');
  await expect(input).toHaveAttribute("accept", "image/*,video/*");
  await input.setInputFiles({ name: "IMG_0001.png", mimeType: "image/png", buffer: PNG.sync.write(png) });
  await expect(page.getByRole("list", { name: "Files to send" })).toContainText("IMG_0001.png");
  expect(await phoneCalls(page, "upload_chunk")).not.toHaveLength(0);
  await page.getByRole("button", { name: "Send" }).tap();
  expect((await phoneCalls(page, "send")).at(-1).args.attachments).toHaveLength(1);
  // Shown from memory, read from the computer in pieces.
  const img = page.getByRole("button", { name: "Open photo IMG_0001.png" }).locator("img");
  await expect(img).toHaveAttribute("src", /^blob:/);
  await expect.poll(() => img.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(40);
  // Opened, the whole photo is read from the computer.
  await page.getByRole("button", { name: "Open photo IMG_0001.png" }).tap();
  await expect(page.getByRole("dialog", { name: "Photo viewer" }).locator("img")).toHaveAttribute("src", /^blob:/);
  const reads = await phoneCalls(page, "media_read");
  expect(reads.some((r: any) => r.args.thumb === false)).toBe(true);
});

test("phone_video_downloads_then_plays", async ({ page }) => {
  const size = 1_200_000;
  const bytes = Buffer.alloc(size, 7);
  const video = {
    id: "v1", name: "clip.mp4", mime: "video/mp4", size, kind: "video", state: "done", has_thumb: false,
    width: 640, height: 360, duration_ms: 3000,
  };
  const msg = {
    id: "m1", contact: SOFIA_KEY, from_me: false, ts: Date.now() - 1000, body: "", reply_to: null, edited: false,
    pinned: false, status: "received", reactions: [], attachments: [video],
  };
  await open(page, {
    cfg: {
      contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: [msg] },
      media: { v1: bytes.toString("base64") }, delay: { media_read: 150 },
    },
  });
  // Her only chat opens by itself.
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  // Nothing is read until it's tapped.
  const play = page.getByRole("button", { name: "Play clip.mp4" });
  await expect(play).toContainText("1.1 MB");
  expect(await phoneCalls(page, "media_read")).toHaveLength(0);
  await play.tap();
  await expect(page.getByRole("progressbar", { name: "Loading clip.mp4" })).toBeVisible();
  // These bytes aren't a playable video: once read, it falls back to a card with Save.
  const card = page.getByRole("group", { name: "clip.mp4" });
  await expect(card).toContainText("Can't play this video here", { timeout: 10_000 });
  const reads = (await phoneCalls(page, "media_read")).map((r: any) => r.args.offset);
  expect(reads).toEqual([0, 524288, 1048576]);
  await expect(card.getByRole("button", { name: "Save" })).toBeVisible();
});

test("phone_shows_thumbnails_until_opened", async ({ page }) => {
  const pic = (w: number) => {
    const p = new PNG({ width: w, height: w });
    p.data.fill(120);
    return PNG.sync.write(p).toString("base64");
  };
  const photo = {
    id: "p1", name: "beach.jpg", mime: "image/png", size: 99, kind: "image", state: "done", has_thumb: true,
    width: 400, height: 400, duration_ms: null,
  };
  const msg = {
    id: "m1", contact: SOFIA_KEY, from_me: false, ts: Date.now() - 1000, body: "", reply_to: null, edited: false,
    pinned: false, status: "received", reactions: [], attachments: [photo],
  };
  await open(page, {
    cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: [msg] }, media: { p1: pic(400), "p1:thumb": pic(20) } },
  });
  const inline = page.getByRole("button", { name: "Open photo beach.jpg" }).locator("img");
  await expect.poll(() => inline.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(20);
  expect((await phoneCalls(page, "media_read")).every((r: any) => r.args.thumb)).toBe(true);
  // The whole photo is read only to look at it.
  await page.getByRole("button", { name: "Open photo beach.jpg" }).tap();
  const big = page.getByRole("dialog", { name: "Photo viewer" }).locator("img");
  await expect.poll(() => big.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(400);
});

test("phone_video_watched_earlier_plays_again_after_others", async ({ page }) => {
  // Reported as 40 MB each: two don't fit in the 60 MB the phone keeps.
  const vid = (id: string, name: string) => ({
    id, name, mime: "video/webm", size: 40 * 1024 * 1024, kind: "video", state: "done", has_thumb: false,
    width: 64, height: 48, duration_ms: 800,
  });
  const msg = (id: string, a: unknown, ago: number) => ({
    id, contact: SOFIA_KEY, from_me: false, ts: Date.now() - ago, body: "", reply_to: null, edited: false,
    pinned: false, status: "received", reactions: [], attachments: [a],
  });
  await open(page, {
    cfg: {
      contacts: [contact(SOFIA_KEY, "Sofía")],
      messages: { [SOFIA_KEY]: [msg("m1", vid("v1", "a.webm"), 2000), msg("m2", vid("v2", "b.webm"), 1000)] },
    },
  });
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  const b64 = await recordWebm(page);
  await page.evaluate((b) => {
    (window as any).__mock.setMedia("v1", b);
    (window as any).__mock.setMedia("v2", b);
  }, b64);
  const a = page.getByRole("group", { name: "a.webm" });
  const b = page.getByRole("group", { name: "b.webm" });

  // A plays and is paused; then B is loaded, which pushes A out of memory.
  await page.getByRole("button", { name: "Play a.webm" }).tap();
  await expect(a.locator("video")).toBeVisible();
  await a.locator("video").evaluate((v: HTMLVideoElement) => v.pause());
  await page.getByRole("button", { name: "Play b.webm" }).tap();
  await expect(b.locator("video")).toBeVisible();
  // A goes back to its Play button instead of pointing at bytes that are gone...
  await expect(page.getByRole("button", { name: "Play a.webm" })).toBeVisible();
  // ...and plays again when tapped.
  await page.getByRole("button", { name: "Play a.webm" }).tap();
  await expect(a.locator("video")).toBeVisible();
  await a.locator("video").evaluate((v: HTMLVideoElement) => new Promise((ok, bad) => {
    v.onloadeddata = ok;
    v.onerror = bad;
    v.load();
  }));
  await expect(a).not.toContainText("Can't play this video here");
});

test("phone_playing_video_is_kept_while_another_loads", async ({ page }) => {
  const vid = (id: string, name: string) => ({
    id, name, mime: "video/webm", size: 40 * 1024 * 1024, kind: "video", state: "done", has_thumb: false,
    width: 64, height: 48, duration_ms: 800,
  });
  const msg = (id: string, a: unknown, ago: number) => ({
    id, contact: SOFIA_KEY, from_me: false, ts: Date.now() - ago, body: "", reply_to: null, edited: false,
    pinned: false, status: "received", reactions: [], attachments: [a],
  });
  await open(page, {
    cfg: {
      contacts: [contact(SOFIA_KEY, "Sofía")],
      messages: { [SOFIA_KEY]: [msg("m1", vid("v1", "a.webm"), 2000), msg("m2", vid("v2", "b.webm"), 1000)] },
    },
  });
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  const b64 = await recordWebm(page);
  await page.evaluate((b) => {
    (window as any).__mock.setMedia("v1", b);
    (window as any).__mock.setMedia("v2", b);
  }, b64);
  const a = page.getByRole("group", { name: "a.webm" });
  await page.getByRole("button", { name: "Play a.webm" }).tap();
  await expect(a.locator("video")).toBeVisible();
  await a.locator("video").evaluate(async (v: HTMLVideoElement) => {
    v.muted = true;
    v.loop = true;
    await v.play();
  });
  await page.getByRole("button", { name: "Play b.webm" }).tap();
  await expect(page.getByRole("group", { name: "b.webm" }).locator("video")).toBeVisible();
  // A is still playing from bytes that are still there.
  await expect(a.locator("video")).toBeVisible();
  const ok = await a.locator("video").evaluate((v: HTMLVideoElement) => fetch(v.src).then(() => true, () => false));
  expect(ok).toBe(true);
});

test("phone_has_no_updates_section", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")] } });
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  await page.getByRole("button", { name: "Back to chats" }).tap();
  await page.getByRole("button", { name: "Settings" }).tap();
  const dlg = page.getByRole("dialog", { name: "Settings" });
  await expect(dlg).toBeVisible();
  await expect(dlg.getByRole("group", { name: "Updates" })).toHaveCount(0);
  await expect(dlg.getByRole("button", { name: "Check for updates" })).toHaveCount(0);
});

test("phone_has_no_voice_section", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")] } });
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  await page.getByRole("button", { name: "Back to chats" }).tap();
  await page.getByRole("button", { name: "Settings" }).tap();
  const dlg = page.getByRole("dialog", { name: "Settings" });
  await expect(dlg).toBeVisible();
  await expect(dlg.getByRole("group", { name: "Voice" })).toHaveCount(0);
});

test("phone_shows_call_lines_no_call_button", async ({ page }) => {
  const h = history(SOFIA_KEY, 2);
  await open(page, {
    cfg: {
      contacts: [contact(SOFIA_KEY, "Sofía")],
      messages: { [SOFIA_KEY]: h },
      call_lines: { [SOFIA_KEY]: [{ id: "c1", contact: SOFIA_KEY, ts: h[1].ts + 1000, kind: "missed", secs: 0 }] },
    },
  });
  await expect(page.getByRole("list")).toContainText("📞 Missed call from Sofía");
  await expect(page.getByRole("button", { name: "Call", exact: true })).toHaveCount(0);
  // Rings are for computers: a call event changes nothing here.
  await page.evaluate((k) => (window as any).__mock.ring(k), SOFIA_KEY);
  await page.waitForTimeout(300);
  await expect(page.getByRole("dialog", { name: "Incoming call" })).toHaveCount(0);
});

test("phone_shows_no_video_buttons", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")] } });
  await expect(page.getByPlaceholder(/Message Sofía/)).toBeVisible();
  await page.evaluate((k) => (window as any).__mock.ring(k), SOFIA_KEY);
  await page.evaluate(() => (window as any).__mock.callEvent({ phase: "active", peer_screen: "vp8", peer_camera: "vp8" }));
  await page.waitForTimeout(300);
  await expect(page.getByRole("button", { name: "Share screen" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Camera" })).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Video" })).toHaveCount(0);
});

test("phone_shows_link_card_and_no_gif_button", async ({ page }) => {
  const card = {
    url: "https://example.com/post", title: "A great post", description: "All about it", site: "Example",
    image: null, has_image: true, width: 1, height: 1,
  };
  const pic = "data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==";
  const msg = {
    id: "m1", contact: SOFIA_KEY, from_me: false, ts: Date.now() - 1000, body: `look ${card.url}`, reply_to: null,
    edited: false, pinned: false, status: "received", reactions: [], attachments: [], preview: card,
  };
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: [msg] }, previews: { [card.url]: card }, preview_images: { m1: pic } } });
  const shown = page.getByRole("group", { name: "Link preview: A great post" });
  await expect(shown).toContainText("All about it");
  // The picture comes on its own, not inside the message list.
  await expect(shown.locator("img")).toHaveAttribute("src", pic);
  expect(await phoneCalls(page, "preview_image")).toHaveLength(1);
  await expect(page.getByRole("button", { name: "GIFs" })).toHaveCount(0);
  // Phones don't fetch previews while typing.
  await page.getByPlaceholder(/Message Sofía/).fill(`see ${card.url}`);
  await page.waitForTimeout(900);
  expect(await phoneCalls(page, "link_preview")).toHaveLength(0);
});

test("phone_plays_small_gifs_whole", async ({ page }) => {
  const pic = (w: number) => {
    const p = new PNG({ width: w, height: w });
    p.data.fill(120);
    return PNG.sync.write(p).toString("base64");
  };
  const gif = {
    id: "g1", name: "party.gif", mime: "image/gif", size: 99, kind: "image", state: "done", has_thumb: true,
    width: 40, height: 40, duration_ms: null,
  };
  const msg = {
    id: "m1", contact: SOFIA_KEY, from_me: false, ts: Date.now() - 1000, body: "", reply_to: null, edited: false,
    pinned: false, status: "received", reactions: [], attachments: [gif],
  };
  await open(page, {
    cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: [msg] }, media: { g1: pic(40), "g1:thumb": pic(20) } },
  });
  const inline = page.getByRole("button", { name: "Open photo party.gif" }).locator("img");
  await expect.poll(() => inline.evaluate((i: HTMLImageElement) => i.naturalWidth)).toBe(40);
});

test("phone_uses_custom_emoji", async ({ page }) => {
  const pic = "data:image/gif;base64,R0lGODlhAQABAIAAAP///wAAACH5BAEAAAAALAAAAAABAAEAAAICRAEAOw==";
  const list = Array.from({ length: 30 }, (_, i) => ({ name: `e${i + 10}`, hash: (i + 10).toString(16).padStart(64, "0") }));
  const images = Object.fromEntries(list.map((e) => [e.hash, pic]));
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: history(SOFIA_KEY, 3) }, their_emojis: { [SOFIA_KEY]: list }, emoji_images: images, emoji_ms: 20 } });
  await page.getByRole("button", { name: "Emoji", exact: true }).tap();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await expect(picker.getByRole("group", { name: "Sofía's emoji" }).locator("img")).toHaveCount(30);
  // Emoji are added on the computer.
  await expect(picker.getByRole("button", { name: "Add your own emoji" })).toHaveCount(0);
  // The computer hangs up on a phone with too many answers waiting.
  expect(await page.evaluate(() => (window as any).__mock.emojiLoadsMost)).toBeLessThanOrEqual(4);
  await picker.getByRole("button", { name: ":e10:" }).tap();
  await expect(page.getByPlaceholder("Message Sofía…")).toHaveValue(":e10:");
  await page.getByRole("button", { name: "Send" }).tap();
  await expect(page.locator(".msg .text img")).toHaveAttribute("alt", ":e10:");
});

test("phone_with_an_older_computer_has_no_custom_emoji", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: history(SOFIA_KEY, 3) }, no_custom_emoji: true } });
  await page.getByRole("button", { name: "Emoji", exact: true }).tap();
  const picker = page.getByRole("dialog", { name: "Emoji" });
  await expect(picker.getByRole("button", { name: "grinning face", exact: true })).toBeVisible();
  await expect(picker.getByRole("button", { name: "Custom emoji" })).toHaveCount(0);
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("phone_shows_vault_lines_but_no_vault", async ({ page }) => {
  const line = { id: "l1", contact: SOFIA_KEY, ts: Date.now(), mine: false, count: 1 };
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: history(SOFIA_KEY, 3) }, vault_lines: { [SOFIA_KEY]: [line] } } });
  await expect(page.locator(".callline")).toHaveText("Sofía added a file to the vault");
  await expect(page.getByRole("button", { name: /vault/i })).toHaveCount(0);
  expect(await phoneCalls(page, "vault_list")).toHaveLength(0);
});

test("phone_with_an_older_computer_has_no_vault_lines", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: history(SOFIA_KEY, 3) }, no_vault: true } });
  await expect(page.locator(".msg").first()).toBeVisible();
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("phone_groups", async ({ page }) => {
  const GROUP = "dd".repeat(32);
  const person = (key: string, name: string, more = {}) => ({ key, name, avatar_b64: null, state: "direct", me: false, owner: false, code: null, ...more });
  const group = {
    id: GROUP, name: "Map team", past: [], mine: true, active: true, kept: 1, unread: 0,
    members: [person("11".repeat(32), "Marco", { me: true, owner: true }), person(SOFIA_KEY, "Sofía"), person(PABLO_KEY, "Pablo")],
  };
  const msg = { ...history(GROUP, 1)[0], from_me: false, from: SOFIA_KEY, body: "hola" };
  await open(page, { cfg: { contacts: two.contacts, groups: [group], messages: { [GROUP]: [msg] } } });
  await expect(page.getByRole("button", { name: "New group" })).toHaveCount(0);
  await page.getByRole("navigation").getByRole("button", { name: /Map team/ }).tap();
  await expect(page.locator(".author")).toHaveText("Sofía");
  await page.getByPlaceholder("Message Map team…").fill("hey");
  await page.getByRole("button", { name: "Send" }).tap();
  await expect(page.getByRole("listitem").filter({ hasText: "hey" })).toBeVisible();
  await page.getByRole("button", { name: "People in the group" }).tap();
  const dlg = page.getByRole("dialog", { name: "Map team" });
  await expect(dlg.getByRole("listitem")).toHaveCount(3);
  // Seen from the phone, changed on the computer.
  await expect(dlg.getByRole("button", { name: /Rename|Remove|Leave|Add/ })).toHaveCount(0);
  await page.waitForTimeout(400);
  const b = (await dlg.boundingBox())!;
  expect(b.x + b.width).toBeLessThanOrEqual(page.viewportSize()!.width);
  await page.screenshot({ path: "test-results/phone-group.png" });
});

test("phone_finds_files", async ({ page }) => {
  const att = { id: "b".repeat(32), name: "plan.pdf", mime: "application/pdf", size: 2048, kind: "file", state: "done", has_thumb: false, width: null, height: null, duration_ms: null };
  const msg = { ...history(SOFIA_KEY, 1)[0], body: "", attachments: [att] };
  await open(page, { cfg: { ...two, messages: { [SOFIA_KEY]: [msg], [PABLO_KEY]: [] } } });
  await page.getByRole("navigation").getByRole("button", { name: /Sofía/ }).tap();
  await page.getByRole("button", { name: "Files in this chat" }).tap();
  const panel = page.getByRole("dialog", { name: "Files in this chat" });
  await expect(panel.getByRole("listitem")).toHaveCount(1);
  await page.waitForTimeout(300);
  await page.screenshot({ path: "test-results/phone-files.png" });
});

test("a_game_is_started_and_played_by_touch", async ({ page }) => {
  const me = "11".repeat(32);
  await open(page, { cfg: { me: { name: "Marco", key: me }, contacts: [contact(SOFIA_KEY, "Sofía")] } });
  const box = page.getByPlaceholder("Message Sofía…");
  await expect(box).toBeVisible();
  await page.getByRole("button", { name: "Games" }).tap();
  const list = page.getByRole("dialog");
  await list.getByRole("button", { name: /This or That/ }).tap();
  await list.getByRole("button", { name: "Start" }).tap();
  await expect(list).toHaveCount(0);
  await page.locator(".view .opt").first().tap();
  await expect(page.locator(".view .opt").first()).toHaveAttribute("aria-pressed", "true");
  // Everything fits across the screen.
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.screenshot({ path: "test-results/phone_game.png" });
  await page.getByRole("button", { name: "Back to the chat" }).tap();
  await expect(page.locator(".game")).toContainText("1/20");
});

// Found by a cold read of the code.

test("a tapped notification opens its group", async ({ page }) => {
  const GROUP = "dd".repeat(32);
  const person = (key: string, name: string, more = {}) => ({ key, name, avatar_b64: null, state: "direct", me: false, owner: false, code: null, ...more });
  const group = {
    id: GROUP, name: "Map team", past: [], mine: true, active: true, kept: 0, unread: 0,
    members: [person("11".repeat(32), "Marco", { me: true, owner: true }), person(SOFIA_KEY, "Sofía")],
  };
  await open(page, { cfg: { contacts: two.contacts, groups: [group] } });
  await expect(page.getByRole("navigation").getByRole("button", { name: /Map team/ })).toBeVisible();
  await page.evaluate((chat) => navigator.serviceWorker.dispatchEvent(new MessageEvent("message", { data: { chat } })), GROUP);
  await expect(page.getByPlaceholder("Message Map team…")).toBeVisible();
});

test("a message that comes while everything loads again stays", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")], messages: { [SOFIA_KEY]: history(SOFIA_KEY, 2) } } });
  await expect(page.getByRole("list").getByText("message 1")).toBeVisible();
  await page.evaluate(() => {
    // The answer is made at once, and takes a while to get here.
    const T = (window as any).__TAURI_INTERNALS__;
    const real = T.invoke.bind(T);
    T.invoke = async (c: string, a: unknown) => {
      const out = await real(c, a);
      if (c === "messages") {
        (window as any).__asked = true;
        await new Promise((r) => setTimeout(r, 500));
      }
      return out;
    };
    (window as any).__fake.setState({ state: "offline", since_ms: Date.now() });
    (window as any).__fake.setState({ state: "online" });
  });
  await page.waitForFunction(() => (window as any).__asked);
  await page.evaluate((k) => (window as any).__mock.receive(k, "just now"), SOFIA_KEY);
  const late = page.locator(".msg").filter({ hasText: "just now" });
  await expect(late).toBeVisible();
  await page.waitForTimeout(900);
  await expect(late).toBeVisible();
});

test("text fields don't make an iPhone zoom in", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")] } });
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  const sizes = () => page.locator("input:visible, textarea:visible, select:visible").evaluateAll((l) => l.map((x) => parseFloat(getComputedStyle(x).fontSize)));
  const seen = await sizes();
  await page.getByRole("button", { name: "Files in this chat" }).tap();
  await expect(page.getByLabel("Search files")).toBeVisible();
  seen.push(...(await sizes()));
  await page.keyboard.press("Escape");
  await page.getByRole("button", { name: "Games" }).tap();
  await expect(page.getByLabel("Find a game")).toBeVisible();
  seen.push(...(await sizes()));
  expect(seen.length).toBeGreaterThan(3);
  expect(Math.min(...seen)).toBeGreaterThanOrEqual(16);
});

test("nothing to tap is under the status bar", async ({ page }) => {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Emulation.setSafeAreaInsetsOverride" as any, { insets: { top: 59, bottom: 34 } } as any);
  const png = new PNG({ width: 40, height: 30 });
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")] } });
  await page.locator('input[type="file"]').setInputFiles({ name: "a.png", mimeType: "image/png", buffer: PNG.sync.write(png) });
  await expect(page.getByRole("list", { name: "Files to send" })).toContainText("a.png");
  await page.getByRole("button", { name: "Send" }).tap();
  await page.getByRole("button", { name: "Open photo a.png" }).tap();
  const viewer = page.getByRole("dialog", { name: "Photo viewer" });
  for (const b of await viewer.locator("header button").all()) expect((await b.boundingBox())!.y).toBeGreaterThanOrEqual(59);
  await viewer.getByRole("button", { name: "Close" }).tap();
  await page.getByRole("button", { name: "Games" }).tap();
  const games = page.getByRole("dialog").filter({ has: page.getByLabel("Find a game") });
  await page.waitForTimeout(400);
  expect((await games.getByRole("button", { name: "Close", exact: true }).boundingBox())!.y).toBeGreaterThanOrEqual(59);
});

test("the app starts once the computer is back", async ({ page }) => {
  await open(page, { cfg: { ...two, broken: { get_state: "The connection was lost." } } });
  await expect(page.getByText("The connection was lost.")).toBeVisible();
  await page.evaluate(() => {
    (window as any).__mock.broken = {};
    (window as any).__fake.setState({ state: "offline", since_ms: Date.now() });
    (window as any).__fake.setState({ state: "online" });
  });
  await expect(page.getByRole("navigation").getByRole("button", { name: /Sofía/ })).toBeVisible();
});

test("a video from the phone gets its picture", async ({ page }) => {
  await open(page, { cfg: { contacts: [contact(SOFIA_KEY, "Sofía")] } });
  await expect(page.getByPlaceholder("Message Sofía…")).toBeVisible();
  const clip = Buffer.from(await recordWebm(page), "base64");
  await page.locator('input[type="file"]').setInputFiles({ name: "clip.webm", mimeType: "video/webm", buffer: clip });
  await expect.poll(async () => (await phoneCalls(page, "set_poster")).length).toBe(1);
});

test("notifications move to the computer this phone is paired with now", async ({ page }) => {
  await page.addInitScript(() => {
    const made: number[][] = ((window as any).__made = []);
    const sub = (key: ArrayBuffer) => ({
      options: { applicationServerKey: key },
      unsubscribe: async () => ((current = null), true),
      toJSON: () => ({ endpoint: "https://push.example/" + new Uint8Array(key)[0] }),
    });
    let current: ReturnType<typeof sub> | null = sub(new Uint8Array([1, 2, 3]).buffer);
    const pushManager = {
      getSubscription: async () => current,
      subscribe: async (o: { applicationServerKey: Uint8Array }) => {
        made.push([...o.applicationServerKey]);
        return (current = sub(o.applicationServerKey.slice().buffer as ArrayBuffer));
      },
    };
    Object.defineProperty(navigator.serviceWorker, "ready", { value: Promise.resolve({ pushManager }) });
    Object.defineProperty(Notification, "permission", { value: "granted" });
  });
  await open(page, { cfg: { ...two, vapid: "CQgH" } });
  await expect.poll(async () => (await phoneCalls(page, "push_subscribe")).at(-1)?.args.subscription.endpoint).toBe("https://push.example/9");
  expect(await page.evaluate(() => (window as any).__made)).toEqual([[9, 8, 7]]);
  // The same computer again: nothing to change.
  await page.evaluate(() => {
    (window as any).__fake.setState({ state: "offline", since_ms: Date.now() });
    (window as any).__fake.setState({ state: "online" });
  });
  await expect.poll(async () => (await phoneCalls(page, "push_subscribe")).length).toBe(2);
  expect(await page.evaluate(() => (window as any).__made)).toHaveLength(1);
});
