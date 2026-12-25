import { expect, type Page, test } from "@playwright/test";
import type { GameDetail } from "../src/bindings/GameDetail";
import { login } from "./helpers";

// Playwright hides the scrollbars of headless Chromium; a sideways shift only shows with real ones.
// The low viewport makes the page scroll.
test.use({
  viewport: { width: 1280, height: 300 },
  launchOptions: {
    executablePath: process.env.PLAYWRIGHT_CHROMIUM || undefined,
    ignoreDefaultArgs: ["--hide-scrollbars"],
  },
});

test("opening a select doesn't shift the page sideways", async ({ page }) => {
  await login(page, "/settings");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  const scrollbar = await page.evaluate(() => window.innerWidth - document.documentElement.clientWidth);
  expect(scrollbar, "the test needs a real scrollbar").toBeGreaterThan(0);
  const before = await page.locator("main").boundingBox();
  await page.getByRole("combobox", { name: "Standardmodus" }).click();
  await expect(page.getByRole("listbox")).toBeVisible();
  const after = await page.locator("main").boundingBox();
  expect(after?.width).toBe(before?.width);
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 375, height: 812 }, deviceScaleFactor: 1 });

  test("the games show their status without scrolling sideways", async ({ page }) => {
    await login(page, "/games");
    const row = page.getByRole("row").filter({ has: page.getByRole("link", { name: "Hollow Knight" }) });
    await expect(row.getByText("Braucht dich: Steam Deck")).toBeInViewport({ ratio: 1 });
    await expect(row.getByText("Arbeitszimmer")).toBeInViewport({ ratio: 1 });
  });

  test("the page starts in the upper fifth, the server's state is below it", async ({ page }) => {
    await login(page);
    const title = await page.getByRole("heading", { level: 1 }).boundingBox();
    expect(title?.y).toBeLessThan(812 / 5);
    await expect(page.getByRole("contentinfo").getByRole("button", { name: "Abmelden" })).toBeVisible();
  });

  test("a path keeps its last folder", async ({ page }) => {
    await login(page, "/games/ELDEN%20RING");
    // Files that stay the same are folded, and other tests change which ones those are.
    const paths = page.locator("code[title] > [aria-hidden] > :last-child").filter({ visible: true });
    await expect(paths.first()).toBeVisible();
    for (const name of await paths.all()) {
      expect(await name.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
    }
  });
});

for (const percent of [150, 200]) {
  test(`at ${percent} % font size the versions do not overlap and the lines meet the dots`, async ({
    page,
  }) => {
    await page.setViewportSize({ width: 1280, height: 900 });
    await login(page, "/games/Stardew%20Valley");
    const list = page.getByRole("list", { name: "Versionen" });
    await expect(list.getByRole("listitem").first()).toBeVisible();
    await page.addStyleTag({ content: `html { font-size: ${percent}% }` });
    const rows = await list.getByRole("listitem").evaluateAll((items) =>
      items.map((item) => {
        const button = item.querySelector("button") as HTMLElement;
        const { top, bottom } = item.getBoundingClientRect();
        const text = [...button.children].map((e) => e.getBoundingClientRect());
        return {
          middle: (top + bottom) / 2,
          fits: text.every((t) => t.top >= top && t.bottom <= bottom),
        };
      }),
    );
    expect(rows.map((r) => r.fits)).toEqual(rows.map(() => true));
    // Each row's dot stands at the middle of its text.
    const dots = await list
      .locator("xpath=preceding-sibling::*")
      .locator("g > circle:last-child")
      .evaluateAll((circles) =>
        circles.map((c) => {
          const box = c.getBoundingClientRect();
          return (box.top + box.bottom) / 2;
        }),
      );
    expect(dots).toHaveLength(rows.length);
    for (const [i, dot] of dots.entries()) expect(Math.abs(dot - (rows[i]?.middle ?? 0))).toBeLessThan(2);
  });
}

/** Elden Ring as the server has it, with 20 more versions before its first one. */
async function longHistory(page: Page) {
  await page.route("**/api/games/ELDEN%20RING", async (route) => {
    const response = await route.fetch();
    const game: GameDetail = await response.json();
    const first = game.versions.at(-1);
    if (!first) throw new Error("no version");
    const more = Array.from({ length: 20 }, (_, i) => ({
      ...first,
      meta: { ...first.meta, id: `more-${i}`, parent: i === 19 ? first.meta.id : `more-${i + 1}` },
    }));
    const versions = game.versions.slice(0, -1);
    await route.fulfill({ response, json: { ...game, versions: [...versions, ...more, first] } });
  });
}

test.describe("the version chosen far down a long history", () => {
  const chooseLast = async (page: Page) => {
    await longHistory(page);
    await login(page, "/games/ELDEN%20RING");
    const last = page.getByRole("list", { name: "Versionen" }).getByRole("button").last();
    await last.focus();
    await page.keyboard.press("Enter");
    await expect(last).toHaveAttribute("aria-pressed", "true");
    return { last, panel: page.getByRole("region", { name: /Wohnzimmer-PC$/ }) };
  };

  test("stays in view next to the list, which keeps the focus", async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 400 });
    const { last, panel } = await chooseLast(page);
    await expect(panel.getByRole("heading")).toBeInViewport({ ratio: 1 });
    await expect(last).toBeFocused();
    await expect(last).toBeInViewport({ ratio: 1 });
    // The same in the middle of the list.
    const middle = page.getByRole("list", { name: "Versionen" }).getByRole("button").nth(12);
    await middle.click();
    await expect(middle).toHaveAttribute("aria-pressed", "true");
    await expect(panel.getByRole("heading")).toBeInViewport({ ratio: 1 });
    // Higher than the window, it scrolls on its own.
    const download = panel.getByRole("link", { name: "Herunterladen" });
    await expect(download).not.toBeInViewport();
    const before = await page.evaluate(() => window.scrollY);
    await download.focus();
    await expect(download).toBeInViewport();
    expect(await page.evaluate(() => window.scrollY)).toBe(before);
  });

  for (const reducedMotion of ["reduce", "no-preference"] as const) {
    test(`is led to on a phone (reduced motion: ${reducedMotion})`, async ({ page }) => {
      await page.setViewportSize({ width: 375, height: 600 });
      await page.emulateMedia({ reducedMotion });
      const { panel } = await chooseLast(page);
      await expect(panel).toBeFocused();
      await expect(panel.getByRole("heading")).toBeInViewport({ ratio: 1 });
    });
  }
});

test.describe("in a low window", () => {
  test.use({ viewport: { width: 700, height: 320 } });

  test("a dialog scrolls, and its close button stays", async ({ page }) => {
    await login(page, "/devices");
    await page.getByRole("button", { name: "Gerät hinzufügen" }).click();
    const dialog = page.getByRole("dialog", { name: "Neues Gerät koppeln" });
    const close = dialog.getByRole("button", { name: "Schließen" });
    await expect(dialog.getByRole("heading")).toBeInViewport({ ratio: 1 });
    const waiting = dialog.getByRole("status");
    await expect(waiting).not.toBeInViewport();
    await dialog.getByRole("heading").hover();
    await page.mouse.wheel(0, 2_000);
    await expect(waiting).toBeInViewport({ ratio: 1 });
    await expect(close).toBeInViewport({ ratio: 1 });
    await close.click();
    await expect(dialog).toBeHidden();
  });

  test("a select's list is no higher than the room it has", async ({ page }) => {
    await login(page, "/settings");
    await expect(page.getByRole("combobox", { name: "Standardmodus" })).toBeVisible();
    await page.addStyleTag({ content: "html { font-size: 250% }" });
    await page.getByRole("combobox", { name: "Standardmodus" }).click();
    const list = page.getByRole("listbox");
    await expect(list).toBeVisible();
    const { bottom, top } = await list.evaluate((e) => e.getBoundingClientRect().toJSON());
    expect(bottom).toBeLessThanOrEqual(320);
    expect(top).toBeGreaterThanOrEqual(0);
    await page.keyboard.press("End");
    await expect(page.getByRole("option").last()).toBeInViewport({ ratio: 1 });
  });
});
