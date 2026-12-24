// Finding a game, starting it and coming back to it.
import { test, expect, type Page } from "@playwright/test";
import { fileURLToPath } from "node:url";

const MOCK = fileURLToPath(new URL("./mock-backend.js", import.meta.url));
const [ME, SOFIA, PABLO] = ["11", "aa", "cc"].map((x) => x.repeat(32));
const GROUP = "99".repeat(32);
const contact = (key: string, name: string, state = "direct") => ({ key, code: `yakluu:${name}`, name, avatar_b64: null, state, safety_number: "1", kept: 1 });
const person = (key: string, name: string) => ({ key, name, avatar_b64: null, state: "direct", me: key === ME, owner: key === ME, code: null });
const team = { id: GROUP, name: "Map team", members: [person(ME, "Marco"), person(SOFIA, "Sofía"), person(PABLO, "Pablo")], past: [], mine: true, active: true, kept: 1, unread: 0 };

async function open(page: Page, cfg: Record<string, unknown> = {}, chat = /Sofía/) {
  page.on("dialog", (d) => { throw new Error(`unexpected dialog: ${d.message()}`); });
  page.on("pageerror", (e) => { throw e; });
  await page.addInitScript((c) => ((window as any).__MOCK_CONFIG__ = c), { first_run: false, me: { name: "Marco", key: ME }, contacts: [contact(SOFIA, "Sofía")], ...cfg });
  await page.addInitScript({ path: MOCK });
  await page.goto("/");
  await page.getByRole("button", { name: chat }).first().click();
}
const box = (page: Page) => page.getByPlaceholder(/^Message /);
const calls = (page: Page, cmd: string) => page.evaluate((c) => (window as any).__mock.calls.filter((x: any) => x.cmd === c).map((x: any) => x.args), cmd);
const outside = (page: Page, who: string, chat: string, x: unknown) => page.evaluate(([w, c, y]) => (window as any).__mock.fromOutside(w, c, y), [who, chat, x] as const);
const gameMessage = (start: object, more: object = {}) => ({ id: "f0".repeat(16), contact: SOFIA, from_me: false, ts: Date.now() - 1000, body: "🎮 A game", reply_to: null, edited: false, pinned: false, status: "received", reactions: [], attachments: [], preview: null, emojis: [], from: null, waiting_for: [], game: JSON.stringify(start), ...more });
const withGame = (start: object) => ({ messages: { [SOFIA]: [gameMessage(start)] }, game_moves: { ["f0".repeat(16)]: [{ who: SOFIA, n: 0, data: JSON.stringify(start) }] } });

test("a game is found, set up and started", async ({ page }) => {
  await open(page);
  await page.getByRole("button", { name: "Games" }).click();
  const d = page.getByRole("dialog");
  await expect(d.locator("button.tile")).toHaveCount(30);
  await page.waitForTimeout(300);
  await page.screenshot({ path: "test-results/games_picker.png" });
  await d.getByLabel("Find a game").fill("tetris");
  await expect(d.locator("button.tile")).toHaveCount(1);
  await d.getByLabel("Find a game").fill("would you");
  await d.getByLabel("Find a game").press("Enter");
  await d.getByRole("radio", { name: "Couples" }).click();
  await page.screenshot({ path: "test-results/games_setup.png" });
  await d.getByRole("button", { name: "Start" }).click();
  await expect(page.locator(".view .opt")).toHaveCount(2);
  const [s] = await calls(page, "game_start");
  expect(JSON.parse(s.start)).toMatchObject({ g: "rather", players: expect.arrayContaining([ME, SOFIA]), opt: { mode: "couples", rounds: 10 } });
  expect(s.text).toContain("Would You Rather");
  // The keys are the game's now, not the button's that opened the list.
  await expect(d).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => !!document.activeElement?.closest(".view"))).toBe(true);
  // Their word shows over the game, and it can be left and opened again.
  await outside(page, SOFIA, SOFIA, { type: "say", text: "hurry up!" });
  await expect(page.locator(".said")).toContainText("hurry up!");
  await page.keyboard.press("Escape");
  await expect(page.locator(".view")).toHaveCount(0);
  await expect(page.locator(".game")).toContainText("Your turn");
  await page.locator(".game").click();
  await expect(page.locator(".view")).toBeVisible();
});

test("questions go on where the last game stopped", async ({ page }) => {
  await open(page);
  const asked: string[] = [];
  for (let i = 0; i < 2; i++) {
    await box(page).fill("/truth friends 10");
    await box(page).press("Enter");
    await page.getByRole("dialog").getByRole("button", { name: "Start" }).click();
    await expect.poll(async () => (await calls(page, "game_start")).length).toBe(i + 1);
    await expect(page.getByRole("dialog")).toHaveCount(0);
    const me = JSON.parse((await calls(page, "game_start"))[i].start).players[0] === ME;
    if (me) {
      await page.getByRole("button", { name: "Truth", exact: true }).click();
      await page.getByRole("button", { name: "Skip this one" }).click();
    } else {
      const id = await page.evaluate(() => (window as any).__mock.lastGame());
      await outside(page, SOFIA, SOFIA, { type: "move", id, move: { who: SOFIA, n: 1, data: '{"pick":"truth"}' } });
      await outside(page, SOFIA, SOFIA, { type: "move", id, move: { who: SOFIA, n: 2, data: '{"skip":true}' } });
    }
    await expect(page.locator(".view li")).toContainText("Skipped");
    asked.push((await page.locator(".view li .q").textContent())!);
    await page.keyboard.press("Escape");
    await expect(page.locator(".view")).toHaveCount(0);
  }
  const [a, b] = (await calls(page, "game_start")).map((x: any) => JSON.parse(x.start).opt);
  expect(b.key).toBe(a.key);
  expect(b.at).toBeGreaterThan(a.at);
  expect(asked[1]).not.toBe(asked[0]);
});

test("questions go on even when the last game was cleared away", async ({ page }) => {
  await open(page);
  const start = async (n: number) => {
    await box(page).fill("/never couples 20");
    await box(page).press("Enter");
    await page.getByRole("dialog").getByRole("button", { name: "Start" }).click();
    await expect.poll(async () => (await calls(page, "game_start")).length).toBe(n);
    await expect(page.getByRole("dialog")).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(page.locator(".view")).toHaveCount(0);
  };
  await start(1);
  // A chat keeps its latest 1000 messages.
  await page.evaluate(() => (window as any).__mock.forget());
  await start(2);
  const [a, b] = (await calls(page, "game_start")).map((x: any) => JSON.parse(x.start).opt);
  expect(b.key).toBe(a.key);
  expect(b.at).toBeGreaterThanOrEqual(a.at + 20);
});

test("slash commands", async ({ page }) => {
  await open(page);
  await box(page).fill("/fl");
  await expect(page.getByRole("option", { name: /flip/ })).toBeVisible();
  await box(page).press("Enter");
  await expect(page.locator(".msg").last()).toContainText(/Heads!|Tails!/);
  await box(page).fill("/roll 3d6");
  await box(page).press("Enter");
  await expect(page.locator(".msg").last()).toContainText(/3d6: \d \+ \d \+ \d = \d+/);
  // What it can't do stays in the box, with a word about it.
  await box(page).fill("/choose pizza");
  await box(page).press("Enter");
  await expect(page.getByRole("alert")).toContainText("Give at least two");
  await expect(box(page)).toHaveValue("/choose pizza");
  // Anything else that begins with a slash is a message.
  await box(page).fill("/etc/hosts is the file");
  await box(page).press("Enter");
  await expect(page.locator(".msg").last()).toContainText("/etc/hosts is the file");
  await box(page).fill("/");
  await page.screenshot({ path: "test-results/games_slash.png" });
});

test("18+ is asked once, before it starts", async ({ page }) => {
  await open(page);
  await box(page).fill("/truth 18+");
  await box(page).press("Enter");
  const d = page.getByRole("dialog");
  await d.getByRole("button", { name: "Start" }).click();
  expect(await calls(page, "game_start")).toHaveLength(0);
  await d.getByRole("button", { name: "Not now" }).click();
  await d.getByRole("button", { name: "Start" }).click();
  await d.getByRole("button", { name: /I'm 18 or older/ }).click();
  await expect(page.locator(".view .stage")).toContainText(/truth or dare\?/i);
  await page.keyboard.press("Escape");
  await box(page).fill("/dare 18+");
  await box(page).press("Enter");
  await d.getByRole("button", { name: "Start" }).click();
  await expect(page.locator(".view")).toBeVisible();
});

test("in a group I say who plays", async ({ page }) => {
  await open(page, { contacts: [contact(SOFIA, "Sofía"), contact(PABLO, "Pablo")], groups: [team], messages: { [GROUP]: [] } }, /Map team/);
  await box(page).fill("/chess");
  await box(page).press("Enter");
  const d = page.getByRole("dialog");
  await expect(d.getByRole("button", { name: "Start" })).toBeDisabled();
  await d.getByRole("button", { name: "Pablo" }).click();
  await d.getByRole("button", { name: "Sofía" }).click();
  await expect(d.getByRole("button", { name: "Pablo" })).toHaveAttribute("aria-pressed", "false");
  await d.getByRole("button", { name: "Start" }).click();
  await expect(page.locator(".view")).toBeVisible();
  const [s] = await calls(page, "game_start");
  expect(JSON.parse(s.start).players.sort()).toEqual([ME, SOFIA]);
});

test("a fast game needs them online", async ({ page }) => {
  const start = { g: "pong", seed: 1, players: [SOFIA, ME], opt: { to: 3 } };
  await open(page, { contacts: [contact(SOFIA, "Sofía", "offline")], ...withGame(start) });
  await page.locator(".game").click();
  await expect(page.locator(".view")).toContainText("Sofía isn't online. This one needs you all here at the same time.");
});

test("a game from a newer app, and one that makes no sense", async ({ page }) => {
  await open(page, withGame({ g: "polo", seed: 1, players: [SOFIA, ME], opt: {} }));
  await expect(page.locator(".game")).toContainText("A new game");
  await expect(page.locator(".game")).toBeDisabled();
  await outside(page, SOFIA, SOFIA, { type: "start", id: "e0".repeat(16), text: "🎮 Odd", start: "{nope" });
  await expect(page.locator(".msg").last()).toContainText("🎮 Odd");
});

test("their move shows in the list of chats", async ({ page }) => {
  await open(page, { contacts: [contact(SOFIA, "Sofía"), contact(PABLO, "Pablo")], ...withGame({ g: "four", seed: 1, players: [SOFIA, ME], opt: {} }) }, /Pablo/);
  await expect(page.getByRole("img", { name: "A game waits for you" })).toHaveCount(0);
  await outside(page, SOFIA, SOFIA, { type: "move", id: "f0".repeat(16), move: { who: SOFIA, n: 1, data: "3" } });
  await expect(page.getByRole("img", { name: "A game waits for you" })).toBeVisible();
});
