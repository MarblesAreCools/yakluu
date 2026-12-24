import { test, expect, type Page } from "@playwright/test";
import { KEYS, PHONE, shots, status, table } from "./table";

const ready = (p: Page) => p.getByRole("button", { name: /I'm ready|Next round/ }).click();

test("snake: a round to the end", async ({ browser }) => {
  const t = await table(browser, { g: "snake", seed: 4, opt: { to: 1 } });
  const [a, b] = t.pages;
  await ready(a);
  await expect(a.getByText("You: ready")).toBeVisible();
  await ready(b);
  await expect(b.locator(".count")).toBeVisible();
  await expect(b.locator(".count")).toHaveCount(0, { timeout: 5000 });
  // Sofía turns away from the wall; Marco runs into it.
  await b.keyboard.press("ArrowUp");
  await a.waitForTimeout(500);
  await shots(t, "snake");
  await expect.poll(() => b.locator("polyline").nth(1).getAttribute("points").then((p) => p === null || new Set(p.split(" ").map((c) => c.split(",")[1])).size > 1)).toBe(true);
  await b.keyboard.press("ArrowLeft");
  await expect(status(b)).toHaveText("You won!", { timeout: 9000 });
  await expect(status(a)).toHaveText("Sofía won!");
  await t.close();
});

test("a round stops when someone leaves", async ({ browser }) => {
  const t = await table(browser, { g: "blocks", seed: 4, opt: { to: 1 } }, { viewport: PHONE });
  const [a, b] = t.pages;
  await expect(a.getByText("Sofía: here")).toBeVisible();
  await ready(a);
  await ready(b);
  await expect(a.locator(".count")).toBeVisible();
  await expect(a.locator(".count")).toHaveCount(0, { timeout: 5000 });
  await b.getByRole("button", { name: "Back to the chat" }).click();
  await expect(a.getByText("It starts when Sofía opens the game too.")).toBeVisible({ timeout: 8000 });
  await b.locator(".game").click();
  await expect(a.getByText("Sofía: here")).toBeVisible();
  await t.close();
});

test("blocks: whoever piles up to the top loses", async ({ browser }) => {
  const t = await table(browser, { g: "blocks", seed: 4, opt: { to: 1 } });
  const [a, b] = t.pages;
  await ready(a);
  await ready(b);
  await expect(b.locator(".count")).toBeVisible();
  await expect(b.locator(".count")).toHaveCount(0, { timeout: 5000 });
  for (let i = 0; i < 5; i++) await b.keyboard.press("Space");
  // The other board shows what landed: four squares a piece.
  await expect.poll(() => a.locator(".mini rect").count()).toBe(20);
  await a.keyboard.press("ArrowLeft");
  await a.keyboard.press("ArrowUp");
  await shots(t, "blocks");
  for (let i = 0; i < 12; i++) await b.keyboard.press("Space");
  await expect(status(a)).toHaveText("You won!");
  await t.close();
});

test("pong: the one who misses gives the point", async ({ browser }) => {
  const t = await table(browser, { g: "pong", seed: 4, opt: { to: 3 } }, { viewport: PHONE });
  const [a, b] = t.pages;
  await ready(a);
  await ready(b);
  await expect(b.locator(".count")).toBeVisible();
  // Marco always stands under the ball, Sofía in a corner.
  await a.evaluate(() => {
    const follow = () => {
      const [f, c] = [document.querySelector(".field")!, document.querySelector(".field circle")];
      const r = c?.getBoundingClientRect();
      if (r) f.dispatchEvent(new PointerEvent("pointermove", { clientX: r.x + r.width / 2, clientY: r.y, bubbles: true }));
      requestAnimationFrame(follow);
    };
    follow();
  });
  await b.locator(".field").hover({ position: { x: 5, y: 300 } });
  await expect.poll(() => a.locator(".field circle").count(), { timeout: 6000 }).toBe(1);
  await shots(t, "pong");
  await expect(status(a)).toHaveText("You won!", { timeout: 25000 });
  await expect(b.locator(".players")).toContainText(/Marco\s*3/);
  await t.close();
});

test("a start that gets lost on the way comes again", async ({ browser }) => {
  const t = await table(browser, { g: "snake", seed: 4, opt: { to: 1 } }, { players: 3 });
  const c = t.pages[2];
  await c.evaluate(() => {
    const m = (window as any).__mock;
    const real = m.fromOutside.bind(m);
    let lost = false;
    m.fromOutside = (who: string, chat: string, x: any) => {
      if (!lost && x.data?.includes('"go"')) return void (lost = true);
      real(who, chat, x);
    };
  });
  await Promise.all(t.pages.map(ready));
  await expect(c.locator(".count")).toBeVisible();
  await t.close();
});

const GAME = "f0".repeat(16);
/** On `p`, loses the first note for which `which` (a piece of its text) fits. */
const lose = (p: Page, which: string) =>
  p.evaluate((which) => {
    const m = (window as any).__mock;
    const real = m.fromOutside.bind(m);
    let lost = false;
    m.fromOutside = (who: string, chat: string, x: any) => {
      if (!lost && x.type === "play" && x.data.includes(which)) return void (lost = true);
      real(who, chat, x);
    };
  }, which);
const counted = async (p: Page) => {
  await expect(p.locator(".count")).toBeVisible();
  await expect(p.locator(".count")).toHaveCount(0, { timeout: 5000 });
};

test("the same game open on their other device doesn't stop a round", async ({ browser }) => {
  const t = await table(browser, { g: "snake", seed: 4, opt: { to: 1 } });
  const [a, b] = t.pages;
  // Sofía's computer has it open too, and isn't ready.
  await a.evaluate(([game, who]) => {
    const say = () => (window as any).__mock.fromOutside(who, who, { type: "play", id: game, data: '{"k":"h","r":-1,"o":-1,"i":"her computer"}' });
    say();
    setInterval(say, 400);
  }, [GAME, KEYS[1]]);
  await ready(a);
  await ready(b);
  await counted(a);
  const head = () => a.locator("polyline").first().getAttribute("points");
  const before = await head();
  await expect.poll(head).not.toBe(before);
  await a.waitForTimeout(1500);
  await expect(a.getByRole("button", { name: /I'm ready/ })).toHaveCount(0);
  await t.close();
});

test("pong goes on when the ball gets lost on the way", async ({ browser }) => {
  const t = await table(browser, { g: "pong", seed: 4, opt: { to: 1 } });
  const [a, b] = t.pages;
  await lose(b, '"k":"b"');
  await ready(a);
  await ready(b);
  await expect(b.locator(".field circle")).toHaveCount(1, { timeout: 8000 });
  await t.close();
});

test("a result that couldn't be saved is saved later", async ({ browser }) => {
  const t = await table(browser, { g: "blocks", seed: 4, opt: { to: 1 } });
  const [a, b] = t.pages;
  await a.evaluate(() => ((window as any).__mock.broken.game_move = "Your computer can't be reached."));
  await ready(a);
  await ready(b);
  await counted(b);
  for (let i = 0; i < 17; i++) await b.keyboard.press("Space");
  await expect(a.getByRole("alert")).toContainText("can't be reached");
  await a.evaluate(() => delete (window as any).__mock.broken.game_move);
  await expect(status(a)).toHaveText("You won!");
  await expect(a.locator(".players")).toContainText(/You\s*1/);
  await t.close();
});

test("a key held when a round ends doesn't hold on in the next", async ({ browser }) => {
  const t = await table(browser, { g: "blocks", seed: 4, opt: { to: 2 } });
  const [a, b] = t.pages;
  await ready(a);
  await ready(b);
  await counted(b);
  await b.keyboard.down("ArrowLeft");
  const over = b.getByText("You won that round");
  while (!(await over.isVisible())) await a.keyboard.press("Space", { delay: 40 });
  await b.keyboard.up("ArrowLeft");
  // Marco's last space may have pressed the button.
  if (!(await a.getByText("You: ready").isVisible())) await ready(a);
  await ready(b);
  await counted(b);
  await b.waitForTimeout(700);
  await b.keyboard.press("Space");
  await expect.poll(() => a.locator(".mini rect").count()).toBe(4);
  const left = await a.locator(".mini rect").evaluateAll((l) => Math.min(...l.map((r) => Number(r.getAttribute("x")))));
  expect(left).toBeGreaterThan(1);
  await t.close();
});

test("the lobby leaves whoever is writing alone", async ({ browser }) => {
  const t = await table(browser, { g: "snake", seed: 4, opt: { to: 1 } });
  const [a, b] = t.pages;
  const box = a.getByPlaceholder("Message Sofía…");
  await a.evaluate((k) => (window as any).__mock.connection(k, "offline"), KEYS[1]);
  await expect(a.getByText("Sofía isn't online")).toBeVisible();
  await box.click();
  await a.keyboard.type("open the ");
  await a.evaluate((k) => (window as any).__mock.connection(k, "direct"), KEYS[1]);
  await expect(a.getByRole("button", { name: "I'm ready" })).toBeVisible();
  await a.keyboard.type("game now!");
  await expect(box).toHaveValue("open the game now!");
  await expect(b.getByText("Marco: here")).toBeVisible();
  await t.close();
});

test("blocks for three: whoever was out before an interruption is back in", async ({ browser }) => {
  const t = await table(browser, { g: "blocks", seed: 4, opt: { to: 1 } }, { players: 3 });
  const [a, b, c] = t.pages;
  await Promise.all(t.pages.map(ready));
  await counted(b);
  for (let i = 0; i < 17; i++) await b.keyboard.press("Space");
  await expect(a.locator(".mini.out")).toHaveCount(1);
  await c.getByRole("button", { name: "Back to the chat" }).click();
  await expect(a.getByText("It starts when Pablo opens the game too.")).toBeVisible({ timeout: 8000 });
  await c.locator(".game").click();
  await ready(c);
  await counted(a);
  await a.waitForTimeout(1300);
  await expect(a.locator(".mini.out")).toHaveCount(0);
  await t.close();
});

test("snake: two apples on one square break nothing", async ({ browser }) => {
  const t = await table(browser, { g: "snake", seed: 4, opt: { to: 1 } });
  const b = t.pages[1];
  await b.evaluate(() => {
    const f = { e: 4, t: 3, s: ["3,3,1,1:33", "12,12,3,1:11"], f: [[5, 5], [5, 5], [7, 7], [9, 9]] };
    const m = (window as any).__mock;
    const real = m.fromOutside.bind(m);
    // From the device Marco plays on: right after it's heard.
    m.fromOutside = (who: string, chat: string, x: any) => {
      real(who, chat, x);
      if (x.type === "play") real(who, chat, { ...x, data: JSON.stringify({ k: "f", f, i: JSON.parse(x.data).i }) });
    };
  });
  await expect(b.locator(".food")).toHaveCount(4);
  await t.close();
});

for (const g of ["blocks", "snake"])
  test(`${g}: the next round waits for both, and counts`, async ({ browser }) => {
    test.setTimeout(60_000);
    const t = await table(browser, { g, seed: 4, opt: { to: 2 } });
    const [a, b] = t.pages;
    // Nobody steers a snake: both hit something. Blocks: Marco piles up.
    const lose = async () => {
      if (g === "blocks") for (let i = 0; i < 17; i++) await a.keyboard.press("Space");
    };
    const next = (p: Page) => p.getByRole("button", { name: "Next round" });
    await ready(a);
    await ready(b);
    await counted(a);
    await lose();
    for (const p of [a, b]) await expect(p.locator(".stage h3")).toBeVisible({ timeout: 15000 });
    // Longer than it takes to hear from each other again.
    for (let i = 0; i < 10; i++) {
      await b.waitForTimeout(250);
      await expect(next(b)).toBeVisible({ timeout: 1 });
      await expect(b.locator(".count")).toHaveCount(0, { timeout: 1 });
    }
    if (await next(a).isVisible()) await next(a).click();
    await next(b).click();
    await counted(a);
    await lose();
    if (g === "blocks") await expect(status(b)).toHaveText("You won!");
    else await expect(a.locator(".stage h3")).toBeVisible({ timeout: 15000 });
    await t.close();
  });
