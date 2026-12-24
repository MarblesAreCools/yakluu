import { test, expect } from "@playwright/test";
import { deal, draw } from "../src/lib/games/deck.ts";
import type { Options } from "../src/lib/games/engine.ts";
import { words } from "../src/lib/games/questions/draw.ts";
import { topic } from "../src/lib/games/questions/trivia.ts";
import { gridOf, near, pathOf } from "../src/lib/games/rules/grid.ts";
import { answers } from "../src/lib/games/words/answers.ts";
import { loadWords } from "../src/lib/games/words/hunt.ts";
import { PHONE, shots, status, table } from "./table";

const start = async (g: string, seed: number, opt: Options) => ({ g, seed, opt: await deal(g, opt, [], seed) });
const SIZES = [["computer", undefined], ["phone", PHONE]] as const;

for (const [where, viewport] of SIZES)
  test(`word duel on a ${where}`, async ({ browser }) => {
    const g = await start("word", 3, { lang: "en", words: 1 });
    const word = answers("en")[draw(g.opt, 0)];
    const t = await table(browser, g, { viewport });
    const [a, b] = t.pages;
    await expect(a.getByRole("button", { name: "Q", exact: true })).toBeVisible();
    await a.keyboard.type("zzzzz");
    await a.keyboard.press("Enter");
    await expect(a.getByText("ZZZZZ isn't in the word list")).toBeVisible();
    for (let i = 0; i < 5; i++) await a.keyboard.press("Backspace");
    for (const w of ["crane", "moist"]) {
      await a.keyboard.type(w);
      await a.keyboard.press("Enter");
      await expect(a.getByRole("img", { name: new RegExp(`^${w[0].toUpperCase()}, `) }).first()).toBeVisible();
    }
    for (const c of "house") await b.getByRole("button", { name: new RegExp(`^${c.toUpperCase()}(,|$)`) }).click();
    await b.getByRole("button", { name: "Enter", exact: true }).click();
    // The other's tries: how many, but not which.
    await expect(b.getByRole("img", { name: "2 of 6 tries" })).toBeVisible();
    await expect(b.getByText("moist")).toHaveCount(0);
    await a.keyboard.type("bl");
    await shots(t, `word-${where}`);
    await a.keyboard.press("Backspace");
    await a.keyboard.press("Backspace");
    await a.keyboard.type(word);
    await a.keyboard.press("Enter");
    await expect(a.getByText("You got it in 3")).toBeVisible();
    await expect(status(a)).toHaveText("Sofía's turn");
    await expect(b.getByRole("img", { name: "3 of 6 tries, found it" })).toBeVisible();
    await shots(t, `word-half-${where}`);
    await b.keyboard.type(word);
    await b.keyboard.press("Enter");
    await expect(status(b)).toHaveText("You won!");
    await expect(status(a)).toHaveText("Sofía won!");
    await expect(a.locator(".p b")).toHaveText(["4", "5"]);
    await shots(t, `word-end-${where}`);
    await t.close();
  });

test("word duel in Spanish, three words, three players", async ({ browser }) => {
  const g = await start("word", 8, { lang: "es", words: 3 });
  const words = [0, 1, 2].map((i) => answers("es")[draw(g.opt, i)]);
  const t = await table(browser, g, { players: 3, viewport: PHONE });
  const a = t.pages[0];
  await expect(a.getByRole("button", { name: "Ñ" })).toBeVisible();
  // Letters go to the message box while it has the focus.
  await a.locator("textarea").focus();
  await a.keyboard.type("hola");
  await expect(a.locator("textarea")).toHaveValue("hola");
  await expect(a.locator(".tile.typed")).toHaveCount(0);
  await a.locator(".view").focus();
  for (const w of words) {
    await a.keyboard.type(w);
    await a.keyboard.press("Enter");
    await expect(a.getByText("You got it in 1")).toBeVisible();
    if (w !== words[2]) await a.keyboard.press("Enter");
  }
  await expect(status(a)).toHaveText("Waiting for Sofía and Pablo");
  await a.getByRole("button", { name: "Word 1" }).click();
  await expect(a.getByRole("img", { name: words[0].toUpperCase() }).first()).toBeVisible();
  // Nothing's given away.
  await expect(t.pages[1].locator(".p b")).toHaveText(["0", "0", "0"]);
  await shots(t, "word-three");
  await t.close();
});

for (const [where, viewport] of SIZES)
  test(`word hunt on a ${where}`, async ({ browser }) => {
    const g = await start("grid", 21, { lang: "en", minutes: 1 });
    const letters = gridOf(21, "en");
    const { good } = await loadWords("en");
    const [one, two, three, four] = good.filter((w) => pathOf(letters, w)).sort((x, y) => y.length - x.length);
    const t = await table(browser, g, { viewport });
    const [a, b] = t.pages;
    await a.clock.install();
    const cell = (p: typeof a, i: number) => p.getByRole("group", { name: "Letters" }).getByRole("button").nth(i);
    await expect(a.getByText("You have 1 minute")).toBeVisible();
    await a.getByRole("button", { name: "Start" }).click();
    // Dragged.
    const way = pathOf(letters, one)!;
    for (const [k, i] of way.entries()) {
      const r = (await cell(a, i).boundingBox())!;
      await a.mouse.move(r.x + r.width / 2, r.y + r.height / 2, { steps: 3 });
      if (!k) await a.mouse.down();
    }
    await expect(a.locator(".typing")).toHaveText(one);
    if (where === "phone") await shots(t, "grid-drag");
    await a.mouse.up();
    await expect(a.getByText(`${one.toUpperCase()} +`)).toBeVisible();
    // Tapped, and typed.
    for (const i of pathOf(letters, two)!) await cell(a, i).click();
    await a.getByRole("button", { name: "Enter", exact: true }).click();
    await a.keyboard.type(three);
    await a.keyboard.press("Enter");
    await expect(a.getByRole("heading", { name: "3 words" })).toBeVisible();
    await a.keyboard.type(three);
    await a.keyboard.press("Enter");
    await expect(a.getByText(`You already have ${three.toUpperCase()}`)).toBeVisible();
    // Two letters that don't touch.
    const far = letters.findIndex((_, i) => i && !near(0, i));
    await cell(a, 0).click();
    await cell(a, far).click();
    await expect(a.locator(".typing")).toHaveText(letters[far]);
    await a.getByRole("button", { name: "Clear" }).click();
    await shots(t, `grid-${where}`);
    // Closing it doesn't stop the clock, or lose anything.
    await a.getByRole("button", { name: "Back to the chat" }).click();
    await a.clock.fastForward(20_000);
    await a.locator(".game").click();
    await expect(a.getByRole("heading", { name: "3 words" })).toBeVisible();
    await expect(a.getByRole("timer")).toHaveText(/^0:[0-3]\d$/);
    await a.clock.fastForward(45_000);
    await expect(a.getByText("You found 3 words.")).toBeVisible();
    await expect(status(b)).toHaveText("Your turn");
    await expect(b.getByText(one)).toHaveCount(0);
    await b.getByRole("button", { name: "Start" }).click();
    for (const w of [one, four]) {
      await b.keyboard.type(w);
      await b.keyboard.press("Enter");
    }
    await b.getByRole("button", { name: "I'm done" }).click();
    await b.getByRole("button", { name: "Sure?" }).click();
    for (const p of [a, b]) {
      await expect(p.getByRole("button", { name: `${one}, found by more than one` })).toHaveCount(2);
      await expect(p.getByText("Nobody found")).toBeVisible();
    }
    await a.getByRole("button", { name: new RegExp(`^${two}, `) }).click();
    await shots(t, `grid-end-${where}`);
    await t.close();
  });

for (const [where, viewport] of SIZES)
  test(`trivia on a ${where}`, async ({ browser }) => {
    const g = await start("trivia", 5, { topic: "mix", rounds: 10 });
    const q = (i: number) => topic("mix")[draw(g.opt, i)];
    const t = await table(browser, g, { viewport });
    const [a, b] = t.pages;
    await a.clock.install();
    const pick = async (p: typeof a, i: number, which: number) => {
      await expect(p.getByRole("heading", { name: q(i)[0] })).toBeVisible();
      await p.locator("button.option").filter({ has: p.getByText(q(i)[which], { exact: true }) }).click();
    };
    await a.getByRole("button", { name: "Start" }).click();
    await expect(a.locator("button.option")).toHaveCount(4);
    await a.clock.fastForward(3000);
    await shots(t, `trivia-${where}`);
    await pick(a, 0, 1);
    await expect(a.getByText(/^Right: \+14\d$/)).toBeVisible();
    await expect(a.getByText("Still to answer: Sofía")).toBeVisible();
    await expect(a.locator(".p b")).toHaveText(["0", "0"]);
    // Too late, with the game closed.
    await a.getByRole("button", { name: "Next question" }).click();
    await a.getByRole("button", { name: "Back to the chat" }).click();
    await a.clock.fastForward(25_000);
    await a.locator(".game").click();
    await expect(a.getByText("Time's up")).toBeVisible();
    await b.getByRole("button", { name: "Start" }).click();
    await pick(b, 0, 2);
    await expect(b.getByText("Not this time")).toBeVisible();
    await expect(b.locator(".option.right .who")).toHaveText("Marco");
    await expect(b.locator(".option.wrong .who")).toHaveText("You");
    await shots(t, `trivia-after-${where}`);
    for (let i = 1; i < 10; i++) {
      for (const p of [a, b]) {
        if (p === a && i === 1) continue;
        await p.getByRole("button", { name: "Next question" }).click();
        await pick(p, i, p === a ? 1 : 1 + (i % 2));
      }
    }
    await expect(status(a)).toHaveText("You won!");
    await expect(status(b)).toHaveText("Marco won!");
    await a.getByRole("button", { name: "Question before" }).click();
    await expect(a.getByText("Question 9 of 10")).toBeVisible();
    await shots(t, `trivia-end-${where}`);
    await t.close();
  });

for (const [where, viewport] of SIZES)
  test(`draw and guess on a ${where}`, async ({ browser }) => {
    const g = await start("draw", 12, { level: "easy", turns: 1 });
    const word = words.easy[draw(g.opt, 0)];
    const t = await table(browser, g, { viewport });
    const [a, b] = t.pages;
    await expect(b.getByText("Marco is choosing a word")).toBeVisible();
    await shots(t, `draw-pick-${where}`);
    await a.getByRole("button", { name: word, exact: true }).click();
    const paper = a.getByRole("application", { name: "Paper to draw on" });
    const box = (await paper.boundingBox())!;
    const line = async (...points: [number, number][]) => {
      for (const [i, [x, y]] of points.entries()) {
        await a.mouse.move(box.x + box.width * x, box.y + box.height * y, { steps: 4 });
        if (!i) await a.mouse.down();
      }
      await a.mouse.up();
    };
    const circle = (cx: number, cy: number, r: number) => Array.from({ length: 25 }, (_, i) => [cx + r * 0.75 * Math.cos(i / 3.82), cy + r * Math.sin(i / 3.82)] as [number, number]);
    await line(...circle(0.5, 0.5, 0.35));
    await a.getByRole("button", { name: "Red", exact: true }).click();
    await a.getByRole("button", { name: "Thick" }).click();
    await line([0.4, 0.65], [0.5, 0.72], [0.6, 0.65]);
    await a.getByRole("button", { name: "Blue", exact: true }).click();
    await line([0.42, 0.4]);
    await line([0.58, 0.4]);
    await line([0.05, 0.05], [0.2, 0.9]);
    await expect(paper.locator("path")).toHaveCount(5);
    // Whoever's there sees it grow, but can't guess yet.
    const theirs = b.getByRole("img", { name: "Marco's drawing" });
    await expect(theirs.locator("path")).toHaveCount(5);
    await a.getByRole("button", { name: "Undo" }).click();
    await expect(theirs.locator("path")).toHaveCount(4);
    await a.getByRole("button", { name: "Clear" }).click();
    await expect(theirs.locator("path")).toHaveCount(0);
    await a.getByRole("button", { name: "Undo" }).click();
    await expect(theirs.locator("path")).toHaveCount(4);
    await expect(b.getByRole("textbox", { name: "Your guess" })).toHaveCount(0);
    // It's all still there after closing the game, on both sides.
    for (const p of [a, b]) {
      await p.getByRole("button", { name: "Back to the chat" }).click();
      await p.locator(".game").click();
    }
    await expect(paper.locator("path")).toHaveCount(4);
    await expect(theirs.locator("path")).toHaveCount(4);
    await shots(t, `draw-${where}`);
    const before = await paper.locator("path").evaluateAll((all) => all.map((x) => x.getAttribute("d")));
    await a.getByRole("button", { name: "Send it" }).click();
    const guess = b.getByRole("textbox", { name: "Your guess" });
    await expect(theirs.locator("path")).toHaveCount(4);
    expect(await theirs.locator("path").evaluateAll((all) => all.map((x) => x.getAttribute("d")))).toEqual(before);
    // Played back, stroke by stroke.
    await b.getByRole("button", { name: "Watch it again" }).click();
    await expect(theirs.locator("path")).toHaveCount(1);
    await expect(theirs.locator("path")).toHaveCount(4, { timeout: 10_000 });
    for (const w of ["zzzz", `${word}qq`.slice(1, -1)]) {
      await guess.fill(w);
      await b.getByRole("button", { name: "Guess", exact: true }).click();
    }
    await expect(b.getByText("4 tries left")).toBeVisible();
    expect((await b.locator(".view").innerHTML()).toLowerCase()).not.toContain(word.toLowerCase());
    await expect(a.getByText("zzzz")).toBeVisible();
    await shots(t, `draw-guess-${where}`);
    await guess.fill(`${word.toUpperCase()}s`);
    await guess.press("Enter");
    for (const p of [a, b]) await expect(p.locator(".word")).toHaveText(word);
    await expect(a.getByText("Got it in 3 tries: +4")).toBeVisible();
    await expect(a.locator(".p b")).toHaveText(["2", "4"]);
    await shots(t, `draw-shown-${where}`);
    // The other way round, and nobody finds it.
    await b.getByRole("button", { name: "My turn to draw" }).click();
    await a.getByRole("button", { name: "Next drawing" }).click();
    await b.locator(".choice").first().click();
    const p2 = (await b.getByRole("application").boundingBox())!;
    await b.mouse.click(p2.x + 80, p2.y + 80);
    await b.getByRole("button", { name: "Send it" }).click();
    for (const w of ["qa", "qb", "qc", "qd", "qe", "qf"]) {
      await a.getByRole("textbox", { name: "Your guess" }).fill(w);
      await a.getByRole("button", { name: "Guess", exact: true }).click();
      await expect(a.getByText(w, { exact: true })).toBeVisible();
    }
    await expect(status(b)).toHaveText("You won!");
    await a.getByRole("button", { name: "Drawing before" }).click();
    await expect(a.locator(".word")).toHaveText(word);
    await t.close();
  });

test("a long drawing by finger, three players, one of them late", async ({ browser }) => {
  const t = await table(browser, await start("draw", 4, { level: "hard", turns: 1 }), { players: 3, viewport: PHONE });
  const [a, b, c] = t.pages;
  await c.getByRole("button", { name: "Back to the chat" }).click();
  await a.locator(".choice").first().click();
  const r = (await a.getByRole("application").boundingBox())!;
  const cdp = await a.context().newCDPSession(a);
  await cdp.send("Emulation.setTouchEmulationEnabled", { enabled: true });
  const touch = (type: "touchStart" | "touchMove" | "touchEnd", x = 0, y = 0) => cdp.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x: r.x + r.width * x, y: r.y + r.height * y }] });
  // Up and down all over, from the top: a page that scrolls would lose the finger.
  for (let k = 0; k < 6; k++) {
    await touch("touchStart", 0.05, 0.05);
    for (let i = 1; i < 90; i++) await touch("touchMove", 0.05 + i / 100, i % 2 ? 0.95 - k / 50 : 0.05 + k / 50);
    await touch("touchEnd");
  }
  const drawn = a.getByRole("application").locator("path");
  const lines = () => drawn.evaluateAll((all) => all.map((x) => x.getAttribute("d")).join(""));
  expect(await drawn.count()).toBeGreaterThanOrEqual(6);
  const all = await lines();
  const seen = (p: typeof a) => p.getByRole("img", { name: "Marco's drawing" }).locator("path").evaluateAll((x) => x.map((y) => y.getAttribute("d")).join(""));
  await expect.poll(async () => (await seen(b)).length).toBeGreaterThan(all.length / 2);
  // The second part doesn't get through at first.
  await a.evaluate(() => {
    const inside = (window as any).__TAURI_INTERNALS__;
    const invoke = inside.invoke;
    inside.invoke = (cmd: string, args: any) => {
      if (cmd !== "game_move" || args.n !== 3) return invoke.call(inside, cmd, args);
      inside.invoke = invoke;
      return Promise.reject("No connection.");
    };
  });
  await a.getByRole("button", { name: "Send it" }).click();
  await a.getByRole("button", { name: "Send the rest" }).click();
  await expect(status(a)).toHaveText("Waiting for Sofía and Pablo");
  await expect(a.locator(".view .error")).toHaveCount(0);
  const moves = await a.evaluate(() => (window as any).__TAURI_INTERNALS__.invoke("game_moves", { id: "f0".repeat(16) }));
  expect(moves.length).toBeGreaterThan(3);
  expect(Math.max(...moves.map((m: { data: string }) => m.data.length))).toBeLessThanOrEqual(4000);
  await c.locator(".game").click();
  for (const p of [b, c]) await expect.poll(() => seen(p)).toBe(all);
  // What Sofía tries is her secret while Pablo still guesses.
  await b.getByRole("textbox", { name: "Your guess" }).fill("banana");
  await b.getByRole("button", { name: "Guess", exact: true }).click();
  await expect(c.getByText("1 try", { exact: true })).toBeVisible();
  await expect(c.getByText("banana")).toHaveCount(0);
  await expect(a.getByText("banana")).toBeVisible();
  await shots(t, "draw-three");
  await t.close();
});
