import { test, expect, type Page } from "@playwright/test";
import { deal } from "../src/lib/games/deck";
import { PHONE, shots, status, table } from "./table";

const start = async (g: string, opt: Record<string, string | number>) => ({ g, seed: 7, opt: await deal(g, opt, [], 7) });

test("truth or dare", async ({ browser }) => {
  const t = await table(browser, await start("truth", { mode: "friends", rounds: 10 }));
  const [a, b] = t.pages;
  await a.getByRole("button", { name: "Truth", exact: true }).click();
  const q = await a.locator(".card p").first().textContent();
  await expect(b.locator(".card p").first()).toHaveText(q!);
  await a.getByRole("textbox", { name: /Your answer/ }).fill("Only on Sundays");
  // Typing in the game doesn't end up in the chat's message box.
  await expect(a.getByPlaceholder("Message Sofía…")).toHaveValue("");
  await a.getByRole("button", { name: "Done" }).click();
  await expect(b.locator("li")).toContainText("Only on Sundays");
  await b.getByRole("button", { name: "Dare", exact: true }).click();
  await shots(t, "truth");
  await b.getByRole("button", { name: "Skip this one" }).click();
  await expect(a.locator("li").first()).toContainText("Skipped");
  await expect(status(a)).toHaveText("Your turn");
  await t.close();
});

for (const g of ["rather", "never", "likely", "pick"])
  test(`${g}: answers stay hidden until I've given mine`, async ({ browser }) => {
    const t = await table(browser, await start(g, { mode: "couples", rounds: 10 }), { viewport: g === "never" ? undefined : PHONE });
    const [a, b] = t.pages;
    const opts = (p: Page) => p.locator(".opt");
    await opts(a).first().click();
    await expect(a.getByText("Waiting for Sofía", { exact: true }).last()).toBeVisible();
    await expect(b.locator(".opt i")).toHaveCount(0);
    await opts(b).nth(1).click();
    await expect(b.getByText("Different!")).toBeVisible();
    await expect(a.getByText("Different!")).toBeVisible();
    await shots(t, g);
    for (let i = 1; i < 10; i++)
      for (const p of [a, b]) {
        await p.getByRole("button", { name: "Next" }).click();
        await opts(p).first().click();
      }
    await expect(status(a)).toHaveText("You chose the same 9 out of 10 times");
    await t.close();
  });

test("18+ questions are for those who asked for them", async ({ browser }) => {
  const t = await table(browser, await start("rather", { mode: "adults", rounds: 10 }));
  const [a, b] = t.pages;
  await expect(a.locator(".card")).toHaveCount(0);
  await a.getByRole("button", { name: /I'm 18 or older/ }).click();
  await expect(a.locator(".opt")).toHaveCount(2);
  await expect(b.locator(".opt")).toHaveCount(0);
  await b.getByRole("button", { name: "Not now" }).click();
  await expect(b.locator(".view")).toHaveCount(0);
  await t.close();
});

test("18+ games aren't begun again by those who haven't asked for them", async ({ browser }) => {
  const t = await table(browser, await start("truth", { mode: "adults", rounds: 1 }));
  const [a, b] = t.pages;
  await a.getByRole("button", { name: /I'm 18 or older/ }).click();
  await a.getByRole("button", { name: "Truth", exact: true }).click();
  await a.getByRole("button", { name: "Skip this one" }).click();
  await expect(a.getByRole("button", { name: "Play again" })).toBeVisible();
  await expect(status(b)).toHaveText((await status(a).textContent())!);
  await expect(b.getByRole("button", { name: "Play again" })).toHaveCount(0);
  await t.close();
});

test("how well do you know me, three people", async ({ browser }) => {
  const t = await table(browser, await start("know", { mode: "friends", rounds: 6 }), { players: 3, viewport: PHONE });
  const [a, b, c] = t.pages;
  await b.getByRole("textbox", { name: "What will Marco say?" }).fill("Pizza!");
  await b.locator(".stage").getByRole("button", { name: "Send" }).click();
  await a.getByRole("textbox", { name: "Your true answer" }).fill("pizza");
  await a.locator(".stage").getByRole("button", { name: "Send" }).click();
  await expect(c.getByText("Pizza!")).toHaveCount(0);
  await c.getByRole("textbox", { name: "What will Marco say?" }).fill("Soup");
  await c.locator(".stage").getByRole("button", { name: "Send" }).click();
  // The same word counts by itself; Marco may see it differently.
  await expect(a.getByRole("button", { name: "Sofía's guess is right" })).toHaveAttribute("aria-pressed", "true");
  await expect(a.getByRole("button", { name: "Pablo's guess is right" })).toHaveAttribute("aria-pressed", "false");
  await shots(t, "know");
  await a.getByRole("button", { name: "Next question" }).click();
  await expect(b.locator("li")).toContainText("✓ You: Pizza!");
  await expect(status(b)).toHaveText("Your turn");
  await t.close();
});

test("two truths and a lie", async ({ browser }) => {
  const t = await table(browser, { g: "lie", seed: 1, opt: {} });
  const [a, b] = t.pages;
  for (const [p, l] of [[a, 1], [b, 2]] as const) {
    for (let i = 0; i < 3; i++) await p.getByRole("textbox", { name: `Thing ${i + 1}` }).fill(`${p === a ? "Marco" : "Sofía"} thing ${i + 1}`);
    await p.getByRole("button", { name: "Lie?" }).nth(l).click();
    await p.locator(".stage").getByRole("button", { name: "Send" }).click();
  }
  await expect(a.locator("section", { hasText: "Sofía" }).last().getByText("Lie", { exact: true })).toHaveCount(0);
  await a.getByRole("button", { name: "Sofía thing 3" }).click();
  await b.getByRole("button", { name: "Marco thing 1" }).click();
  await expect(status(a)).toHaveText("You won!");
  await shots(t, "lie");
  await t.close();
});
