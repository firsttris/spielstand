import { expect, test } from "@playwright/test";
import { login } from "./helpers";

test("a removed version is listed on the game's page and can be brought back", async ({ page }) => {
  await login(page, "/games/ELDEN%20RING");
  const versions = page.getByRole("list", { name: "Versionen" }).getByRole("listitem");
  // Listed after the versions: they are there to be counted.
  await page.getByText("1 entfernte Version").click();
  const before = await versions.count();
  await expect(page.getByText(/endgültig weg am/)).toBeVisible();
  await page.getByRole("button", { name: "Zurückholen und behalten" }).click();
  await expect(versions).toHaveCount(before + 1);
  await expect(page.getByText("1 entfernte Version")).toBeHidden();
  await expect(versions.getByText("Behalten")).toBeVisible();
});
