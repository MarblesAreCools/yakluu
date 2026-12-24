import { test, expect, type Page } from "@playwright/test";
import { rules as pairs } from "../src/lib/games/rules/pairs";
import { KEYS, PHONE, shots, status, table } from "./table";

const press = (p: Page, name: string | RegExp) => p.locator(".stage").getByRole("button", { name, exact: true }).click();
/** Nothing sticks out or needs scrolling. */
const fitsIn = async (pages: Page[]) => {
  for (const p of pages) expect(await p.locator(".stage").evaluate((e) => [e.scrollHeight - e.clientHeight, e.scrollWidth - e.clientWidth])).toEqual([0, 0]);
};

for (const [where, viewport] of [["computer", undefined], ["phone", PHONE]] as const) {
  test(`tic-tac-toe on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "tictactoe", seed: 1, opt: { kind: "ultimate" } }, { viewport });
    const [a, b] = t.pages;
    await press(a, "Board middle, top left");
    await expect(b.getByRole("button", { name: "Board middle, top", exact: true })).toBeDisabled();
    // Marco wins the middle board: Sofía always sends him back there.
    for (const [x, y] of [["top left, middle", "middle, top"], ["top, middle", "middle, left"], ["left, middle", "middle, top right"]]) {
      await press(b, `Board ${x}`);
      await press(a, `Board ${y}`);
    }
    await expect(b.getByRole("group", { name: "Board middle, won by Marco" })).toBeVisible();
    await shots(t, `tictactoe-${where}`);
    await fitsIn(t.pages);
    // Sent there once more, he may choose, but not in there.
    await press(b, "Board top right, middle");
    await expect(a.getByRole("button", { name: "Board middle, right", exact: true })).toBeDisabled();
    await a.screenshot({ path: `test-results/game-tictactoe-choose-${where}.png` });
    await press(a, "Board bottom, left");
    await expect(status(b)).toHaveText("Your turn");
    await t.close();
  });

  test(`classic tic-tac-toe to the end on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "tictactoe", seed: 1, opt: { kind: "classic" } }, { viewport });
    const [a, b] = t.pages;
    for (const [p, cell] of [[a, "middle"], [b, "top"], [a, "top left"], [b, "bottom right"], [a, "left"], [b, "right"], [a, "bottom left"]] as const)
      await p.locator(".stage").getByRole("button", { name: cell, exact: true }).click();
    await expect(status(a)).toHaveText("You won!");
    await expect(status(b)).toHaveText("Marco won!");
    await shots(t, `ttt-classic-${where}`);
    await t.close();
  });

  test(`chess to the end on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "chess", seed: 1, opt: {} }, { viewport });
    const [a, b] = t.pages;
    const go = async (p: Page, from: string, to: string) => {
      await press(p, new RegExp(`^${from},`));
      await press(p, new RegExp(`^${to}\\b.*you can go here`));
    };
    // Takes its way to the last row: a pawn that becomes a knight, then checkmate.
    for (const [x, y] of [["a2 a4", "b7 b5"], ["a4 b5", "a7 a6"], ["b5 a6", "c8 b7"], ["a6 b7", "b8 c6"]]) {
      await go(a, ...(x.split(" ") as [string, string]));
      await go(b, ...(y.split(" ") as [string, string]));
    }
    await press(a, /^b7,/);
    await a.screenshot({ path: `test-results/game-chess-picked-${where}.png` });
    await press(a, /^a8/);
    await expect(a.getByRole("group", { name: "What should the pawn become?" })).toBeVisible();
    await a.screenshot({ path: `test-results/game-chess-ask-${where}.png` });
    await press(a, "queen");
    await expect(b.getByRole("button", { name: "a8, white queen" })).toBeVisible();
    await go(b, "d8", "a8");
    await go(a, "a1", "a8");
    await expect(status(b)).toHaveText("Your turn");
    await expect(b.getByText("Check", { exact: true })).toBeVisible();
    await shots(t, `chess-${where}`);
    await fitsIn(t.pages);
    // Seat 1 sits on black's side.
    expect((await b.getByRole("button", { name: /^h8/ }).boundingBox())!.y).toBeGreaterThan((await b.getByRole("button", { name: /^h1/ }).boundingBox())!.y);
    await expect(b.getByRole("button", { name: /^h7/ })).toBeEnabled();
    await go(b, "c6", "d8");
    await t.close();

    const fast = await table(browser, { g: "chess", seed: 2, opt: {} }, { viewport });
    const [c, d] = fast.pages;
    for (const [p, from, to] of [[c, "f2", "f3"], [d, "e7", "e5"], [c, "g2", "g4"], [d, "d8", "h4"]] as const) await go(p, from, to);
    await expect(status(d)).toHaveText("You won!");
    await expect(c.getByText("Checkmate")).toBeVisible();
    await shots(fast, `chess-mate-${where}`);
    await fast.close();
  });

  test(`checkers on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "checkers", seed: 1, opt: {} }, { viewport });
    const [a, b] = t.pages;
    const go = async (p: Page, from: string, to: string) => {
      await press(p, new RegExp(`^${from},`));
      await press(p, `${to}, you can go here`);
    };
    await expect(a.getByRole("group", { name: "Board" })).toBeVisible();
    await a.screenshot({ path: `test-results/game-checkers-start-${where}.png` });
    await go(a, "Row 3, column 3", "Row 4, column 4");
    await go(b, "Row 6, column 6", "Row 5, column 5");
    await expect(a.getByText("You have to jump")).toBeVisible();
    await press(a, /^Row 4, column 4,/);
    await shots(t, `checkers-${where}`);
    await fitsIn(t.pages);
    await press(a, "Row 6, column 6, you can go here");
    await expect(status(b)).toHaveText("Your turn");
    await shots(t, `checkers-jumped-${where}`);
    await expect(b.getByRole("button", { name: "Row 6, column 6, man, Marco" })).toBeVisible();
    await t.close();
  });

  test(`reversi on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "reversi", seed: 1, opt: {} }, { viewport });
    const [a, b] = t.pages;
    for (let i = 0; i < 4; i++) {
      await a.getByRole("button", { name: /you can play here/ }).first().click();
      await b.getByRole("button", { name: /you can play here/ }).last().click();
    }
    await expect(status(a)).toHaveText("Your turn");
    await expect(a.locator(".board button span")).toHaveCount(12);
    await expect(b.locator(".board button span")).toHaveCount(12);
    await shots(t, `reversi-${where}`);
    await fitsIn(t.pages);
    await t.close();
  });

  test(`sea battle to the end on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "sea", seed: 1, opt: {} }, { viewport });
    const [a, b] = t.pages;
    await expect(a.getByRole("button", { name: "Ready" })).toBeVisible();
    await a.screenshot({ path: `test-results/game-sea-place-${where}.png` });
    await fitsIn([a]);
    await press(a, "Mix them");
    await press(a, "Turn it");
    await press(a, "Mix them");
    const cells = async (p: Page) =>
      p.getByRole("button", { name: /, ship of/ }).evaluateAll((list) => list.map((x) => x.getAttribute("aria-label")!.split(",")[0]));
    const all = await cells(b);
    expect(all).toHaveLength(17);
    await press(b, "Ready");
    await expect(status(b)).toHaveText("Marco's turn");
    await b.screenshot({ path: `test-results/game-sea-wait-${where}.png` });
    await press(a, "Ready");
    await expect(status(a)).toHaveText("Your turn");
    const theirs = a.getByRole("group", { name: "Sofía's sea" });
    const shoot = (c: string) => theirs.getByRole("button", { name: c, exact: true }).click();
    // Marco sees nothing of Sofía's ships.
    await expect(theirs.locator(".ship")).toHaveCount(0);
    await expect(theirs.getByRole("button", { name: /ship/ })).toHaveCount(0);
    const water = Array.from({ length: 100 }, (_, i) => `${"ABCDEFGHIJ"[i % 10]}${Math.floor(i / 10) + 1}`).filter((c) => !all.includes(c));
    for (const c of all.slice(0, 7)) await shoot(c);
    await shots(t, `sea-hits-${where}`);
    await fitsIn(t.pages);
    await shoot(water[5]);
    await expect(status(b)).toHaveText("Your turn");
    await expect(a.getByText("Miss", { exact: true })).toBeVisible();
    await shots(t, `sea-missed-${where}`);
    await fitsIn(t.pages);
    // Sofía until she misses.
    const mine = b.getByRole("group", { name: "Marco's sea" });
    while ((await status(b).textContent()) === "Your turn") {
      await mine.locator("button:enabled").nth(33).click();
      await b.waitForTimeout(100);
    }
    for (const c of all.slice(7)) await shoot(c);
    await expect(status(a)).toHaveText("You won!");
    await expect(status(b)).toHaveText("Marco won!");
    await shots(t, `sea-end-${where}`);
    await fitsIn(t.pages);
    await t.close();
  });

  test(`dots and boxes with three on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "dots", seed: 1, opt: { size: 7 } }, { viewport, players: 3 });
    const [a, b, c] = t.pages;
    await press(a, "Flat line, row 1, column 1");
    await press(b, "Flat line, row 2, column 1");
    await press(c, "Standing line, row 1, column 1");
    await press(a, "Standing line, row 1, column 2");
    await expect(status(a)).toHaveText("Your turn");
    await press(a, "Flat line, row 4, column 4");
    await expect(status(b)).toHaveText("Your turn");
    // Beside the line, but nearer to it than to any other.
    const box = (await b.getByRole("button", { name: "Standing line, row 4, column 5" }).boundingBox())!;
    await b.mouse.click(box.x + box.width * 0.75, box.y + box.height * 0.5);
    await expect(c.getByRole("button", { name: "Standing line, row 4, column 5, Sofía" })).toBeVisible();
    await shots(t, `dots-${where}`);
    await fitsIn(t.pages);
    await t.close();
  });

  test(`mancala on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "mancala", seed: 1, opt: {} }, { viewport });
    const [a, b] = t.pages;
    await expect(a.getByRole("group", { name: "Board" })).toBeVisible();
    await a.screenshot({ path: `test-results/game-mancala-start-${where}.png` });
    await press(a, /^You, pit 3:/);
    await expect(a.getByText("you go again")).toBeVisible();
    await press(a, /^You, pit 6:/);
    await press(b, /^You, pit 3:/);
    await press(a, /^You, pit 2:/);
    await expect(status(b)).toHaveText("Your turn");
    // Until the last stone has landed.
    await b.waitForFunction(() => document.getAnimations().every((x) => x.playState === "finished"));
    await shots(t, `mancala-${where}`);
    await fitsIn(t.pages);
    for (const p of [a, b]) await expect(p.getByRole("img", { name: /Marco, store|You, store/ }).first()).toBeVisible();
    await t.close();
  });

  test(`pairs with three on a ${where}`, async ({ browser }) => {
    const { cards } = pairs.setup({ seed: 5, players: 3, opt: { cards: 24 } });
    const twin = (i: number) => cards.findIndex((c, k) => c === cards[i] && k !== i);
    const other = cards.findIndex((_, i) => i > 0 && i !== twin(0));
    const t = await table(browser, { g: "pairs", seed: 5, opt: { cards: 24 } }, { viewport, players: 3 });
    const [a, b, c] = t.pages;
    const turnOver = (p: Page, i: number) => press(p, new RegExp(`^Card ${i + 1},`));
    await turnOver(a, 0);
    await expect(c.getByRole("button", { name: "Card 1, face down" })).toHaveCount(0);
    await turnOver(a, twin(0));
    await expect(status(a)).toHaveText("Your turn");
    await turnOver(a, other);
    const third = cards.findIndex((_, i) => ![0, twin(0), other, twin(other)].includes(i));
    await turnOver(a, third);
    await expect(status(b)).toHaveText("Your turn");
    await shots(t, `pairs-${where}`);
    await fitsIn(t.pages);
    await expect(c.getByRole("button", { name: /face down/ })).toHaveCount(20);
    await turnOver(b, twin(third));
    await expect(c.getByRole("button", { name: /face down/ })).toHaveCount(21);
    await t.close();
  });

  test(`all the pictures of pairs, on a ${where}`, async ({ browser }) => {
    const { cards } = pairs.setup({ seed: 9, players: 2, opt: { cards: 36 } });
    const t = await table(browser, { g: "pairs", seed: 9, opt: { cards: 36 } }, { viewport });
    const [a, b] = t.pages;
    const done = new Set<number>();
    for (let i = 0; i < cards.length; i++) {
      if (done.has(cards[i])) continue;
      done.add(cards[i]);
      await press(a, new RegExp(`^Card ${i + 1},`));
      await press(a, new RegExp(`^Card ${cards.lastIndexOf(cards[i]) + 1},`));
      if (done.size === 9) await shots(t, `pairs-36-${where}`);
    }
    await expect(status(b)).toHaveText("Marco won!");
    await a.screenshot({ path: `test-results/game-pairs-all-${where}.png` });
    await t.close();
  });
}

test("chess: a draw while in check isn't checkmate", async ({ browser }) => {
  const t = await table(browser, { g: "chess", seed: 4, opt: {} });
  const [a, b] = t.pages;
  const at = (x: string) => (8 - Number(x[1])) * 8 + x.charCodeAt(0) - 97;
  const line = "e2e4 e7e6 d1e2 d8h4 a2a3 d7d6 a3a4 e8d8 e2e3 b7b6 e3g5 d8e8 g5b5 e8d8 b5g5 d8e8 g5b5 e8d8 b5g5".split(" ");
  for (const [i, m] of line.entries()) {
    const x = { type: "move", id: "f0".repeat(16), move: { who: KEYS[i % 2], n: (i >> 1) + 1, data: JSON.stringify([at(m.slice(0, 2)), at(m.slice(2))]) } };
    for (const p of [a, b]) await p.evaluate(([who, y]) => (window as any).__mock.fromOutside(who, who, y), [KEYS[i % 2], x] as const);
  }
  await expect(status(a)).toContainText(/draw/i);
  await expect(a.locator(".check")).toHaveText("Check");
  await t.close();
});
