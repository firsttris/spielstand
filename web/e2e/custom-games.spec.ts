import { expect, test } from "@playwright/test";
import { login } from "./helpers";

test("a device's proposed custom game is only backed up there until it is taken over", async ({ page }) => {
  await login(page, "/games/Pixel%20Quest");
  const deck = page.getByRole("listitem", { name: "Steam Deck" });
  await expect(deck.getByText("Eigenes Spiel", { exact: true })).toBeVisible();
  await expect(deck.getByText("Sichert nur")).toBeVisible();
  await expect(deck.getByText(/von diesem PC vorgeschlagen/)).toBeVisible();
  await deck.getByRole("link", { name: "Zu den eigenen Spielen" }).click();

  const list = page.getByRole("list", { name: "Eigene Spiele" });
  const pixel = list.getByRole("listitem", { name: "Pixel Quest" });
  await expect(pixel.getByText("Vorgeschlagen von Steam Deck, gilt nur dort")).toBeVisible();
  await expect(pixel.getByTitle("<xdgData>/PixelQuest/saves")).toBeVisible();
  const hades = list.getByRole("listitem", { name: "Hades II" });
  await expect(hades.getByText("Ergänzt ein bekanntes Spiel")).toBeVisible();

  await pixel.getByRole("button", { name: "Für alle PCs übernehmen" }).click();
  await expect(pixel.getByText("Alle PCs")).toBeVisible();
});

test("a custom game is added for every PC, and a path that catches too much is refused", async ({ page }) => {
  await login(page, "/settings?tab=games");
  await page.getByLabel("Name des Spiels").fill("Tiny Farm");
  await page.getByLabel("Pfade").fill("<home>/*");
  await page.getByRole("button", { name: "Für alle PCs speichern" }).click();
  await expect(
    page.getByText(/<home>\/\*: Der erste Ordner nach dem Platzhalter muss einen Namen haben/),
  ).toBeVisible();

  await page.getByLabel("Pfade").fill("<xdgData>/TinyFarm/saves\n<winAppData>/TinyFarm");
  await page.getByRole("button", { name: "Für alle PCs speichern" }).click();
  const farm = page.getByRole("list", { name: "Eigene Spiele" }).getByRole("listitem", { name: "Tiny Farm" });
  await expect(farm.getByText("Alle PCs")).toBeVisible();
  await expect(farm.getByTitle("<winAppData>/TinyFarm")).toBeVisible();

  // Changing it keeps its name, which the versions belong to.
  await farm.getByRole("button", { name: "Bearbeiten" }).click();
  const editor = page.getByRole("form", { name: "Tiny Farm bearbeiten" });
  await expect(editor.getByLabel("Name des Spiels")).toHaveAttribute("readonly", "");
  await expect(editor.getByLabel("Pfade")).toBeFocused();
  await editor.getByLabel("Pfade").fill("<xdgData>/TinyFarm/slots");
  await editor.getByRole("button", { name: "Für alle PCs speichern" }).click();
  await expect(farm.getByTitle("<xdgData>/TinyFarm/slots")).toBeVisible();

  await farm.getByRole("button", { name: "Entfernen" }).click();
  await expect(farm.getByText(/^Tiny Farm aus den eigenen Spielen entfernen\?/)).toBeVisible();
  await farm.getByRole("button", { name: "Entfernen" }).click();
  await expect(farm).toBeHidden();
});
