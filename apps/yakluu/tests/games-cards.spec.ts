import { test, expect, type Page } from "@playwright/test";
import { field } from "../src/lib/games/rules/mines";
import { PHONE, shots, status, table } from "./table";

const button = (p: Page, name: string | RegExp, exact = false) => p.getByRole("button", { name, exact });
/** Where a device remembers something about the table's game. */
const KEPT = `yakluu.game.${"f0".repeat(16)}`;

for (const [where, viewport] of [["computer", undefined], ["phone", PHONE]] as const) {
  test(`last card, a whole game, on a ${where}`, async ({ browser }) => {
    test.setTimeout(90_000);
    const t = await table(browser, { g: "last", seed: 4, opt: {} }, { viewport });
    await expect(status(t.pages[0])).toHaveText("Your turn");
    for (const p of t.pages) await expect(p.locator(".hand button")).toHaveCount(7);
    await shots(t, `last-${where}`);
    let waited = false;
    for (let i = 0; i < 300; i++) {
      await expect.poll(async () => (await Promise.all(t.pages.map((p) => status(p).textContent()))).some((x) => /Your turn|won/.test(x ?? ""))).toBe(true);
      const said = await Promise.all(t.pages.map((p) => status(p).textContent()));
      if (said.some((x) => x?.includes("won"))) break;
      const me = said.indexOf("Your turn");
      const [p, o] = [t.pages[me], t.pages[1 - me]];
      const mine = p.locator(".hand button:enabled");
      const before = await p.locator(".hand button").count();
      if (await mine.count()) {
        const say = button(p, "Last card!");
        if (await say.isVisible()) await say.click();
        await mine.first().click();
        if (await p.locator(".pick").count()) {
          if (!waited) await shots(t, `last-wild-${where}`);
          waited = true;
          await button(p, "green", true).click();
        }
      } else await button(p, "Draw a card").click();
      await expect(p.locator(".hand button")).not.toHaveCount(before);
      // They see how many there are, not which.
      await expect(o.locator(".other .back")).toHaveText(String(await p.locator(".hand button").count()));
    }
    await shots(t, `last-end-${where}`);
    const said = await Promise.all(t.pages.map((p) => status(p).textContent()));
    expect(said.filter((x) => x === "You won!")).toHaveLength(1);
    await t.close();
  });

  test(`last card with many cards and four players, on a ${where}`, async ({ browser }) => {
    test.setTimeout(90_000);
    const t = await table(browser, { g: "last", seed: 9, opt: {} }, { viewport, players: 4 });
    for (let i = 0; i < 64; i++) {
      const p = t.pages[i % 4];
      await expect(status(p)).toHaveText("Your turn");
      await button(p, "Draw a card").click();
      await expect(p.locator(".hand button")).toHaveCount(8 + Math.floor(i / 4));
      if (await button(p, "Keep it").isVisible()) await button(p, "Keep it").click();
    }
    await expect(status(t.pages[0])).toHaveText("Your turn");
    await shots(t, `last-many-${where}`);
    // All of them can be reached.
    await t.pages[0].locator(".hand button").last().scrollIntoViewIfNeeded();
    await expect(t.pages[0].locator(".hand button").last()).toBeInViewport({ ratio: 1 });
    await t.close();
  });

  test(`five dice on a ${where}`, async ({ browser }) => {
    test.setTimeout(90_000);
    const t = await table(browser, { g: "dice", seed: 3, opt: {} }, { viewport });
    const [a, b] = t.pages;
    await button(a, "Roll the dice").click();
    const dice = a.getByRole("group", { name: "Dice" }).getByRole("button");
    await expect(dice.first()).toHaveAccessibleName(/^[1-6]$/);
    const first = (await dice.first().getAttribute("aria-label"))!;
    await dice.first().click();
    await expect(dice.first()).toHaveAccessibleName(`${first}, kept`);
    await button(a, "Roll again").click();
    await expect(button(a, "Roll again (1 left)")).toBeEnabled();
    await expect(dice.first()).toHaveAccessibleName(`${first}, kept`);
    await expect(b.getByRole("group", { name: "Dice" }).getByRole("button").first()).toHaveAccessibleName(first);
    await button(a, /^Chance/).click();
    await shots(t, `dice-${where}`);
    await button(a, /^Write \d+/).click();
    await expect(b.getByText(/Marco wrote \d+ in Chance/)).toBeVisible();
    // The rest: one roll each, the first open box.
    for (let i = 1; i < 26; i++) {
      const p = t.pages[i % 2];
      await expect(status(p)).toHaveText("Your turn");
      await button(p, "Roll the dice").click();
      await p.locator(".row.open").first().click();
      await button(p, /^Write \d+/).click();
    }
    await expect(status(a)).toHaveText(/won|draw/);
    await expect(a.locator(".players b")).toHaveText(await b.locator(".players b").allTextContents().then((x) => x));
    await shots(t, `dice-end-${where}`);
    await t.close();
  });

  test(`rock paper scissors on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "rps", seed: 1, opt: { to: 3 } }, { viewport });
    const [a, b] = t.pages;
    await button(a, "Paper", true).click();
    await expect(a.getByText("You chose paper. Waiting for Sofía.")).toBeVisible();
    await expect(b.getByText("Marco has chosen.")).toBeVisible();
    // Not what, though: the only paper on the page is the one to choose.
    await expect(b.locator(".arena")).not.toContainText(/paper/i);
    await expect(b.locator(".arena [aria-label*=Paper]")).toHaveCount(0);
    await shots(t, `rps-wait-${where}`);
    await button(b, "Rock", true).click();
    await expect(a.getByText("Paper beats rock. Your round.")).toBeVisible();
    await expect(b.getByText("Paper beats rock. Marco's round.")).toBeVisible();
    await shots(t, `rps-${where}`);
    await button(b, "Scissors", true).click();
    await button(a, "Scissors", true).click();
    await expect(b.getByText("Both scissors. Again!")).toBeVisible();
    for (let i = 0; i < 2; i++) {
      await button(b, "Paper", true).click();
      await button(a, "Scissors", true).click();
      await expect(b.getByText(/^Scissors beat paper/)).toBeVisible();
    }
    await expect(status(a)).toHaveText("You won!");
    await expect(status(b)).toHaveText("Marco won!");
    await t.close();
  });

  test(`hangman on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "hangman", seed: 1, opt: { rounds: 2 } }, { viewport });
    const [a, b] = t.pages;
    await a.getByLabel("Word or phrase").fill("Año 2");
    await expect(button(a, "Start")).toBeDisabled();
    await a.getByLabel("Word or phrase").fill("Montaña rusa");
    await a.getByLabel("Hint").fill("Hold on tight");
    await shots(t, `hangman-set-${where}`);
    await button(a, "Start").click();
    await expect(b.getByText("Hint: Hold on tight")).toBeVisible();
    const secret = async () => expect((await b.content()).toLowerCase()).not.toMatch(/montaña|rusa|monta/);
    await secret();
    await button(b, "n", true).click();
    // Playwright has no such key.
    await b.evaluate(() => window.dispatchEvent(new KeyboardEvent("keydown", { key: "ñ" })));
    await b.keyboard.press("a");
    await expect(b.getByRole("img", { name: "The word: blank blank n blank a ñ a, then blank blank blank a" })).toBeVisible();
    await button(b, "z", true).click();
    await button(b, "x, wrong").waitFor({ state: "detached" });
    await button(b, "x", true).click();
    await expect(a.getByRole("img", { name: "5 of 7 balloons left" })).toBeVisible();
    await secret();
    await shots(t, `hangman-${where}`);
    await button(b, "I know it!").click();
    await b.getByLabel("The whole word or phrase").fill("montana rusa");
    await button(b, "Guess").click();
    await expect(b.getByRole("img", { name: "4 of 7 balloons left" })).toBeVisible();
    await button(b, "I know it!").click();
    await b.getByLabel("The whole word or phrase").fill("montaña rusa");
    await button(b, "Guess").click();
    await expect(a.getByText("Sofía got it:")).toBeVisible();
    await expect(b.getByText("You +4")).toBeVisible();
    await shots(t, `hangman-between-${where}`);
    // The other way round, and nobody finds it.
    await b.getByLabel("Word or phrase").fill("sí");
    await button(b, "Start").click();
    for (const l of "bcdefg") {
      await button(a, l, true).click();
      await expect(button(a, `${l}, wrong`)).toBeVisible();
    }
    await shots(t, `hangman-low-${where}`);
    await button(a, "h", true).click();
    await expect(status(b)).toHaveText("You won!");
    await expect(a.getByText("You didn't get it:")).toBeVisible();
    await t.close();
  });

  test(`reaction test on a ${where}`, async ({ browser }) => {
    test.setTimeout(90_000);
    const t = await table(browser, { g: "react", seed: 1, opt: {} }, { viewport });
    const [a, b] = t.pages;
    await a.locator(".pad").click();
    await shots(t, `react-wait-${where}`);
    await a.locator(".pad").click();
    await expect(a.getByText("Too early")).toBeVisible();
    for (const p of t.pages)
      for (let i = p === a ? 1 : 0; i < 5; i++) {
        await p.waitForTimeout(450);
        await p.keyboard.press("Space");
        await expect(p.locator(".pad.go")).toBeVisible({ timeout: 6000 });
        if (p === a && i === 1) await shots(t, `react-${where}`);
        if (i % 2) await p.keyboard.press("Enter");
        else await p.locator(".pad").click();
        if (p === a && i === 4) {
          await expect(b.getByText("Marco has finished. Your turn: beat it!")).toBeVisible();
          await expect(b.locator(".players")).not.toContainText("ms");
        }
      }
    await expect(status(a)).toHaveText(/won|draw/);
    await expect(a.locator(".race li b")).toHaveText([/^\d+ ms$/, /^\d+ ms$/]);
    await shots(t, `react-end-${where}`);
    await t.close();
  });

  test(`merge race on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "merge", seed: 5, opt: {} }, { viewport });
    const [a, b] = t.pages;
    const grid = (p: Page) => p.locator(".grid");
    // The same tiles for both.
    expect(await grid(a).getAttribute("aria-label")).toBe(await grid(b).getAttribute("aria-label"));
    for (let i = 0; i < 40; i++) await a.keyboard.press(["ArrowLeft", "ArrowDown", "ArrowRight", "ArrowDown"][i % 4]);
    await expect(a.locator(".score")).not.toHaveText("0 points");
    await shots(t, `merge-${where}`);
    // A swipe works as well, and the buttons.
    const box = (await grid(b).boundingBox())!;
    const before = await grid(b).getAttribute("aria-label");
    for (const x of [-90, 90]) {
      await b.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
      await b.mouse.down();
      await b.mouse.move(box.x + box.width / 2 + x, box.y + box.height / 2 + 5, { steps: 4 });
      await b.mouse.up();
    }
    expect(await grid(b).getAttribute("aria-label")).not.toBe(before);
    await button(b, "Up", true).click();
    // It goes on where it was.
    const at = await grid(a).getAttribute("aria-label");
    await button(a, "Back to the chat").click();
    await a.locator(".game").click();
    await expect(grid(a)).toHaveAttribute("aria-label", at!);
    await t.close();
  });

  test(`mine race on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "mines", seed: 5, opt: { level: "easy" } }, { viewport });
    const [a, b] = t.pages;
    const f = field(5, "easy");
    const cell = (p: Page, i: number) => button(p, new RegExp(`^Row ${Math.floor(i / f.w) + 1}, column ${(i % f.w) + 1},`));
    for (const p of t.pages) await expect(p.locator(".ground button:enabled")).toHaveCount(1);
    await shots(t, `mines-start-${where}`);
    for (const p of t.pages) {
      await cell(p, f.start).click();
      const [one, two] = f.mines.flatMap((m, i) => (m ? [i] : []));
      await cell(p, one).click({ button: "right" });
      await expect(cell(p, one)).toHaveAccessibleName(/flag/);
      await cell(p, one).click();
      await expect(cell(p, one)).toHaveAccessibleName(/flag/);
      await cell(p, two).click({ delay: 500 });
      await expect(cell(p, two)).toHaveAccessibleName(/flag/);
      if (p === b) {
        await button(b, "Flag", true).click();
        await cell(b, two).click();
        await expect(cell(b, two)).toHaveAccessibleName(/hidden/);
        await button(b, "Flag", true).click();
        await cell(b, two).click();
        await expect(b.getByText("1 × +10 s")).toBeVisible();
      }
      await shots(t, `mines-${where}`);
      for (let i = 0; i < f.mines.length; i++)
        if (!f.mines[i] && (await cell(p, i).count()) && /hidden/.test((await cell(p, i).getAttribute("aria-label")) ?? "")) await cell(p, i).click();
      if (p === a) await expect(b.getByText("Marco has finished. Your turn: beat it!")).toBeVisible();
    }
    await expect(status(a)).toHaveText("You won!");
    await expect(status(b)).toHaveText("Marco won!");
    await expect(b.locator(".race li b")).toHaveText([/^0:\d\d$/, /^0:\d\d$/]);
    await shots(t, `mines-end-${where}`);
    await t.close();
  });

  test(`the biggest mine field fits a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "mines", seed: 7, opt: { level: "hard" } }, { viewport });
    const [a] = t.pages;
    await a.getByRole("button", { name: /start here/ }).click();
    await shots(t, `mines-hard-${where}`);
    await expect(a.locator(".ground button").last()).toBeInViewport({ ratio: 1 });
    if (viewport) {
      await button(a, "Zoom").click();
      await shots(t, `mines-zoom-${where}`);
    }
    await t.close();
  });
}

test("merge race: the clock goes on while it's closed", async ({ browser }) => {
  const t = await table(browser, { g: "merge", seed: 5, opt: {} }, { storage: { [KEPT]: JSON.stringify({ began: Date.now() - 200_000 }) } });
  // Time ran out for both meanwhile: both send what they had.
  for (const p of t.pages) await expect(status(p)).toHaveText("It's a draw");
  await expect(t.pages[0].locator(".race li b")).toHaveText(["0", "0"]);
  await t.close();
});
