import { expect, test } from "@playwright/test";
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
