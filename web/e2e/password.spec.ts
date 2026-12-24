import { expect, test } from "@playwright/test";
import { login } from "./helpers";

test("the password is changed in the settings, and back", async ({ page }) => {
  await login(page, "/settings");
  const change = async (from: string, to: string) => {
    await page.getByLabel("Aktuelles Passwort").fill(from);
    await page.getByLabel(/^Neues Passwort/).fill(to);
    await page.getByRole("button", { name: "Passwort ändern" }).click();
  };
  await change("not the password", "spielstand-other");
  await expect(page.getByText("Das aktuelle Passwort stimmt nicht.")).toBeVisible();
  await change("spielstand-demo", "spielstand-other");
  await expect(page.getByText("Passwort geändert.")).toBeVisible();
  await change("spielstand-other", "spielstand-demo");
  await expect(page.getByLabel("Aktuelles Passwort")).toHaveValue("");
});
