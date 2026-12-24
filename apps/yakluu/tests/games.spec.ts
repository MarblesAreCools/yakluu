import { test, expect } from "@playwright/test";
import { PHONE, shots, status, table } from "./table";

for (const [where, viewport] of [["computer", undefined], ["phone", PHONE]] as const)
  test(`four in a row, to the end, on a ${where}`, async ({ browser }) => {
    const t = await table(browser, { g: "four", seed: 1, opt: {} }, { viewport });
    const [a, b] = t.pages;
    await expect(status(a)).toHaveText("Your turn");
    await expect(status(b)).toHaveText("Marco's turn");
    for (let i = 0; i < 3; i++) {
      await a.getByRole("button", { name: "Column 3" }).click();
      await b.getByRole("button", { name: "Column 5" }).click();
      await expect(status(a)).toHaveText("Your turn");
    }
    await shots(t, `four-${where}`);
    await a.getByRole("button", { name: "Column 3" }).click();
    await expect(status(a)).toHaveText("You won!");
    await expect(status(b)).toHaveText("Marco won!");
    await b.getByRole("button", { name: "Play again" }).click();
    // Whoever went second starts, and the old one can still be looked at.
    await expect(status(b)).toHaveText("Your turn");
    await a.locator(".said", { hasText: "Let's play Four in a Row!" }).click();
    await expect(status(a)).toHaveText("Sofía's turn");
    await a.getByRole("button", { name: "Back to the chat" }).click();
    await expect(a.locator(".game")).toHaveCount(2);
    await a.locator(".game").first().click();
    await expect(status(a)).toHaveText("You won!");
    await t.close();
  });
