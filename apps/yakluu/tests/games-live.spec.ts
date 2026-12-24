import { test, expect, type Page } from "@playwright/test";
import { PHONE, shots, status, table } from "./table";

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
