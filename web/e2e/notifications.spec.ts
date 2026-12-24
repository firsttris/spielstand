import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { expect, test } from "@playwright/test";
import { login } from "./helpers";

test("notifications are tested before they are on, and the address does not come back", async ({ page }) => {
  const got: { title: string }[] = [];
  const phone = createServer((req, res) => {
    const chunks: Buffer[] = [];
    req.on("data", (chunk: Buffer) => chunks.push(chunk));
    req.on("end", () => {
      got.push(JSON.parse(Buffer.concat(chunks).toString()));
      res.end();
    });
  });
  await new Promise<void>((ready) => phone.listen(0, "127.0.0.1", ready));
  const address = `http://127.0.0.1:${(phone.address() as AddressInfo).port}`;

  await login(page, "/settings");
  await page.getByLabel("Adresse").fill(address);
  await page.getByRole("button", { name: "Testen und einschalten" }).click();
  await expect(page.getByText(/Bei ntfy gehört das Thema dazu/)).toBeVisible();

  await page.getByRole("combobox", { name: "Wohin" }).click();
  await page.getByRole("option", { name: "Webhook" }).click();
  await page.getByRole("button", { name: "Testen und einschalten" }).click();
  await expect(page.getByText("Eingeschaltet: Webhook über 127.0.0.1.", { exact: false })).toBeVisible();
  expect(got.map((message) => message.title)).toEqual(["Benachrichtigungen sind an"]);

  await page.reload();
  await expect(page.getByText("Eingeschaltet: Webhook", { exact: false })).toBeVisible();
  await expect(page.locator("body")).not.toContainText(address);
  await page.getByRole("button", { name: "Ausschalten" }).click();
  await expect(page.getByLabel("Adresse")).toBeVisible();
  phone.close();
});
