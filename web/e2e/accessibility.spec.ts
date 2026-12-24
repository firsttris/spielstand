import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { login, unfoldedNeeds } from "./helpers";

// Every page of the app, checked by axe. `checks pages` (checks.json) compares this list with the
// router's route tree, so a new page cannot be left out.
const PAGES = ["/", "/games", "/games/Hades%20II", "/devices", "/activity", "/settings"];

async function violations(page: Page) {
  const { violations } = await new AxeBuilder({ page }).analyze();
  return violations.map(({ id, nodes }) => ({ id, targets: nodes.map((node) => node.target.join(" ")) }));
}

test("the login page has no accessibility violations", async ({ page }) => {
  await page.goto("/login");
  await expect(page.getByLabel(/Passwort|Password/)).toBeVisible();
  expect(await violations(page)).toEqual([]);
});

const LOOKS = [
  { look: "light", colorScheme: "light", viewport: { width: 1280, height: 900 } },
  { look: "dark", colorScheme: "dark", viewport: { width: 1280, height: 900 } },
  { look: "light, on a phone", colorScheme: "light", viewport: { width: 375, height: 812 } },
  { look: "dark, on a phone", colorScheme: "dark", viewport: { width: 375, height: 812 } },
] as const;

for (const { look, colorScheme, viewport } of LOOKS) {
  test(`no page has accessibility violations (${look})`, async ({ page }) => {
    await page.emulateMedia({ colorScheme });
    await page.setViewportSize(viewport);
    await login(page);
    for (const path of PAGES) {
      await page.goto(path);
      await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
      expect(await violations(page), path).toEqual([]);
    }
    await page.goto("/devices");
    await page.getByRole("button", { name: "Gerät hinzufügen" }).click();
    await expect(page.getByRole("dialog").getByText(/curl/).first()).toBeVisible();
    expect(await violations(page), "adding a device").toEqual([]);
    const close = await page.getByRole("dialog").getByRole("button", { name: "Schließen" }).boundingBox();
    expect(Math.min(close?.width ?? 0, close?.height ?? 0)).toBeGreaterThanOrEqual(24);
    await page.keyboard.press("Escape");
    await page.getByRole("button", { name: "Verwalten" }).first().click();
    await expect(page.getByRole("dialog")).toBeVisible();
    expect(await violations(page), "managing a device").toEqual([]);
  });
}

test('the unfolded "Needs you" has no accessibility violations', async ({ page }) => {
  await login(page);
  const needs = await unfoldedNeeds(page);
  await expect(needs.getByRole("listitem").first()).toBeVisible();
  expect(await violations(page)).toEqual([]);
});

test("the games grid has no accessibility violations", async ({ page }) => {
  await login(page, "/games?view=grid");
  await expect(page.getByRole("list", { name: "Spiele" })).toBeVisible();
  expect(await violations(page)).toEqual([]);
});

test("the dialog with a game's settings has no accessibility violations", async ({ page }) => {
  await login(page, "/games/Hades%20II");
  await page.getByRole("button", { name: "Spiel einstellen" }).click();
  await expect(page.getByRole("dialog")).toBeVisible();
  expect(await violations(page)).toEqual([]);
});

for (const tab of ["games", "data"]) {
  test(`the settings tab ${tab} has no accessibility violations`, async ({ page }) => {
    await login(page, `/settings?tab=${tab}`);
    await expect(page.getByRole("tabpanel")).toBeVisible();
    expect(await violations(page)).toEqual([]);
  });
}
