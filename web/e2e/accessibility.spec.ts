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

for (const path of PAGES) {
  test(`${path} has no accessibility violations`, async ({ page }) => {
    await login(page, path);
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    expect(await violations(page)).toEqual([]);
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
