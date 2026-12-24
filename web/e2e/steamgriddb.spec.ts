import { expect, type Page, test } from "@playwright/test";
import { login } from "./helpers";

// SteamGridDB against the demo's stand-in (crates/server/examples/demo/steamgriddb.rs): no
// network, no real key. Runs after games.spec.ts, which expects the demo without a key.

const KEY = "e2e-not-a-real-key";

/** Every address the page loaded something from, to show that it was only this server. */
function origins(page: Page): Set<string> {
  const seen = new Set<string>();
  page.on("request", (req) => {
    seen.add(new URL(req.url()).origin);
  });
  return seen;
}

test("a SteamGridDB key brings covers Steam lacks, and a cover can be chosen or removed by hand", async ({
  page,
  baseURL,
}) => {
  const seen = origins(page);
  await login(page, "/settings?tab=games");
  // A retry finds the key of the first attempt: start from none.
  const remove = page.getByRole("button", { name: "Schlüssel entfernen" });
  if (await remove.isVisible()) await remove.click();

  await page.getByLabel("API-Schlüssel").fill(KEY);
  await page.getByRole("button", { name: "Schlüssel speichern" }).click();
  await expect(page.getByText("Ein Schlüssel ist gespeichert.")).toBeVisible();
  await expect(page.getByLabel("API-Schlüssel")).toHaveCount(0);
  await page.reload();
  await expect(page.getByText("Ein Schlüssel ist gespeichert.")).toBeVisible();
  await expect(page.locator("body")).not.toContainText(KEY);

  // Zelda's name has exactly one match: it gets a cover. Two games are called Pixel Quest.
  await page.goto("/games");
  const row = (name: string) => page.getByRole("row").filter({ hasText: name });
  await expect(
    row("The Legend of Zelda: Tears of the Kingdom").locator("[data-cover=image] img"),
  ).toBeVisible({
    timeout: 30_000,
  });
  await expect(row("Pixel Quest").locator("[data-cover=initials]")).toHaveText("PQ");

  await page.goto("/games/Pixel%20Quest");
  await page.getByRole("button", { name: "Spiel einstellen" }).click();
  await expect(page.getByText("Noch kein Cover")).toBeVisible();
  await page.getByRole("button", { name: "Cover wählen" }).click();
  const dialog = page.getByRole("dialog", { name: "Cover wählen" });
  await dialog.getByRole("button", { name: "Pixel Quest (2019)" }).click();
  const second = dialog.getByRole("button", { name: "Cover 2" });
  await expect(second).toBeVisible();
  const thumb = second.locator("img");
  await expect(thumb).toHaveAttribute("src", /^\/api\/covers\/thumbs\/\d+$/);
  await expect.poll(() => thumb.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
  await second.click();
  await expect(dialog).toBeHidden();
  await expect(page.locator("header [data-cover=image]")).toBeVisible();
  await expect(page.getByText("Von dir gewählt.")).toBeVisible();

  // Another name finds another game; a single result shows its covers right away.
  await page.getByRole("button", { name: "Cover wählen" }).click();
  await dialog.getByLabel("Name").fill("Zelda");
  await dialog.getByRole("button", { name: "Suchen" }).click();
  await expect(dialog.getByRole("button", { name: "Cover 1" })).toBeVisible();
  await page.keyboard.press("Escape");

  await page.getByRole("button", { name: "Cover entfernen" }).click();
  await expect(page.locator("header [data-cover=initials]")).toHaveText("PQ");
  await expect(page.getByText("Von dir entfernt.")).toBeVisible();
  await page.getByRole("button", { name: "Wieder automatisch" }).click();
  await expect(page.getByText("Noch kein Cover")).toBeVisible();

  expect([...seen]).toEqual([new URL(baseURL ?? "").origin]);
});
