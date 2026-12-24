import { expect, test } from "@playwright/test";
import { login } from "./helpers";

test("a page shows a change at once and does not keep asking", async ({ page }) => {
  await login(page, "/games/Hades%20II");
  await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
  const asked = { at: Date.now() };
  page.on("request", (r) => {
    if (r.url().endsWith("/api/games/Hades%20II")) asked.at = Date.now();
  });
  // Someone else hides the game: the page hears of it, long before it would ask again.
  const hide = (hidden: boolean) =>
    page.request.put("/api/games/Hades%20II/hidden", {
      data: { hidden },
      headers: { "x-spielstand-csrf": "1" },
    });
  await page.getByRole("button", { name: "Spiel einstellen" }).click();
  await hide(true);
  await expect(page.getByRole("button", { name: "Wieder zeigen" })).toBeVisible({ timeout: 4_000 });
  await hide(false);
  await expect(page.getByRole("button", { name: "Ausblenden" })).toBeVisible({ timeout: 4_000 });
  // Once the mirror has the change too, nothing happens any more: asking every five seconds, the
  // page would never be quiet for so long.
  await expect.poll(() => Date.now() - asked.at, { timeout: 25_000 }).toBeGreaterThan(8_000);
});
