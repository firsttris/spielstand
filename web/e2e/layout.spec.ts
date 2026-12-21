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
  await login(page, "/games/Stardew%20Valley");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  const scrollbar = await page.evaluate(() => window.innerWidth - document.documentElement.clientWidth);
  expect(scrollbar, "the test needs a real scrollbar").toBeGreaterThan(0);
  const before = await page.locator("main").boundingBox();
  await page.getByRole("combobox", { name: /^(Modus|Mode)$/ }).click();
  await expect(page.getByRole("listbox")).toBeVisible();
  const after = await page.locator("main").boundingBox();
  expect(after?.width).toBe(before?.width);
});
