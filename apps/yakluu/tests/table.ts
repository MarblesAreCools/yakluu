// Two (or more) whole pages playing each other, each with its own fake backend.
import { expect, type Browser, type Page } from "@playwright/test";
import { fileURLToPath } from "node:url";
import { readFileSync } from "node:fs";
import type { Start } from "../src/lib/games/engine";

const MOCK = fileURLToPath(new URL("./mock-backend.js", import.meta.url));
const CSP: string = JSON.parse(readFileSync(fileURLToPath(new URL("../src-tauri/tauri.conf.json", import.meta.url)), "utf8")).app.security.csp;
const NAMES = ["Marco", "Sofía", "Pablo", "Lucía"];
export const KEYS = ["11", "22", "33", "44"].map((x) => x.repeat(32));
const GROUP = "99".repeat(32);
const GAME = "f0".repeat(16);

export interface Table {
  /** By seat. */
  pages: Page[];
  close(): Promise<void>;
}

/** Everyone sits down at a game that just began, with it open. Seat 0 is Marco, 1 Sofía, 2 Pablo, 3 Lucía. */
export async function table(browser: Browser, start: Omit<Start, "players">, o: { players?: number; viewport?: { width: number; height: number }; storage?: Record<string, string> } = {}): Promise<Table> {
  const n = o.players ?? 2;
  const pages: Page[] = [];
  const full: Start = { ...start, players: KEYS.slice(0, n) };
  const chatOf = (i: number) => (n > 2 ? GROUP : KEYS[1 - i]);
  for (let i = 0; i < n; i++) {
    const context = await browser.newContext({ viewport: o.viewport ?? { width: 1080, height: 720 }, reducedMotion: "reduce" });
    const page = await context.newPage();
    pages.push(page);
    page.on("pageerror", (e) => { throw new Error(`${NAMES[i]}'s page: ${e.message}`); });
    const contacts = KEYS.slice(0, n).map((key, k) => ({ key, code: `yakluu:${k}`, name: NAMES[k], avatar_b64: null, state: "direct", safety_number: "1", kept: 1 })).filter((_, k) => k !== i);
    const person = (key: string, k: number) => ({ key, name: NAMES[k], avatar_b64: null, state: "direct", me: k === i, owner: k === 0, code: null });
    const group = { id: GROUP, name: "Map team", members: KEYS.slice(0, n).map(person), past: [], mine: i === 0, active: true, kept: 1, unread: 0 };
    const chat = chatOf(i);
    const text = JSON.stringify(full);
    const m = { id: GAME, contact: chat, from_me: i === 0, ts: Date.now() - 1000, body: "🎮 A game", reply_to: null, edited: false, pinned: false, status: "delivered", reactions: [], attachments: [], preview: null, emojis: [], from: i && n > 2 ? KEYS[0] : null, waiting_for: [], game: text };
    const cfg = { first_run: false, me: { name: NAMES[i], key: KEYS[i] }, contacts, groups: n > 2 ? [group] : [], messages: { [chat]: [m] }, game_moves: { [GAME]: [{ who: KEYS[0], n: 0, data: text }] } };
    await page.addInitScript(([c, s]) => {
      (window as any).__MOCK_CONFIG__ = c;
      for (const [k, v] of Object.entries(s)) localStorage.setItem(k, v as string);
    }, [cfg, o.storage ?? {}] as const);
    await page.addInitScript({ path: MOCK });
    await page.exposeFunction("goesOut", (x: unknown) =>
      Promise.all(pages.map((p, k) => (k === i ? null : p.evaluate(([w, c, y]) => (window as any).__mock?.fromOutside(w, c, y), [KEYS[i], chatOf(k), x] as const).catch(() => {})))).then(() => {}));
    await page.route("**/*", async (route) => {
      if (route.request().resourceType() !== "document") return route.fallback();
      const res = await route.fetch();
      await route.fulfill({ response: res, headers: { ...res.headers(), "content-security-policy": CSP } });
    });
  }
  await Promise.all(pages.map(async (page) => {
    await page.goto("/");
    await page.evaluate(() => ((window as any).__mock.outside = (x: unknown) => (window as any).goesOut(x)));
    const card = page.locator(".game");
    if (n > 2) await page.getByRole("button", { name: /Map team/ }).click();
    else {
      // A phone starts with the list of chats, a computer with the chat.
      const dm = page.locator("nav .dm").first();
      await expect(card.or(dm).filter({ visible: true }).first()).toBeVisible();
      if (!(await card.isVisible()) && (await dm.isVisible())) await dm.click({ timeout: 3000 }).catch(() => {});
    }
    await card.click();
    await expect(page.locator(".view")).toBeVisible();
  }));
  return { pages, close: async () => void (await Promise.all(pages.map((p) => p.context().close()))) };
}

/** What it says under the game's name. */
export const status = (p: Page) => p.locator(".view header .st");
export async function shots(t: Table, name: string) {
  await Promise.all(t.pages.map((p, i) => p.screenshot({ path: `test-results/game-${name}-${i}.png` })));
}
export const PHONE = { width: 390, height: 760 };
