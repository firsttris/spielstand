import { expect, test } from "@playwright/test";
import { login, unfoldedNeeds } from "./helpers";

const devices = (page: import("@playwright/test").Page) =>
  page.getByRole("list").filter({ has: page.getByRole("listitem", { name: "Wohnzimmer-PC" }) });

test("the game page says where each device keeps the save", async ({ page }) => {
  await login(page, "/games/Hades%20II");
  await expect(page.getByRole("heading", { name: "Auf deinen Geräten" })).toBeVisible();
  const living = devices(page).getByRole("listitem", { name: "Wohnzimmer-PC" });
  await expect(living.getByText("Laufzeit")).toBeVisible();
  await expect(living.getByText("Aktuell")).toBeVisible();
  await expect(living.getByText("/home/tristan/Games/Hades II/prefix", { exact: false })).toBeVisible();
  const deck = devices(page).getByRole("listitem", { name: "Steam Deck" });
  await expect(deck.getByText("/run/media/deck/SD/Games/Hades II/prefix", { exact: false })).toBeVisible();
});

test("a PC that is there backs up at a click", async ({ page }) => {
  await login(page, "/games/ELDEN%20RING");
  const deck = devices(page).getByRole("listitem", { name: "Steam Deck" });
  await deck.getByRole("button", { name: "Jetzt sichern" }).click();
  await expect(deck.getByText(/^An den PC geschickt/)).toBeVisible();
  // The Arbeitszimmer is offline and does not have the game.
  await expect(
    devices(page)
      .getByRole("listitem", { name: "Arbeitszimmer" })
      .getByRole("button", { name: "Jetzt sichern" }),
  ).toHaveCount(0);
});

test("a save another program still syncs is explained", async ({ page }) => {
  await login(page, "/games/Stardew%20Valley");
  const office = devices(page).getByRole("listitem", { name: "Arbeitszimmer" });
  await expect(office.getByText("Sichert nur")).toBeVisible();
  await expect(office.getByText(/Stellwerk synchronisiert diesen Spielstand noch mit/)).toBeVisible();
});

test("several possible prefixes are a question with a choice", async ({ page }) => {
  await login(page, "/games/Hollow%20Knight");
  const deck = devices(page).getByRole("listitem", { name: "Steam Deck" });
  await expect(
    deck.getByText("Mehrere Prefixe könnten zu diesem Spiel gehören. Welcher ist es?"),
  ).toBeVisible();
  await deck.getByRole("combobox").click();
  await page.getByRole("option", { name: "/run/media/deck/SD/Games/Hollow Knight/pfx" }).click();
  const saved = page.waitForResponse((r) => r.url().includes("/prefix") && r.request().method() === "PUT");
  await deck.getByRole("button", { name: "Prefix übernehmen" }).click();
  expect((await saved).ok()).toBeTruthy();
});

test("a game that is not on a device asks for nothing", async ({ page }) => {
  await login(page, "/");
  const needs = await unfoldedNeeds(page);
  await expect(needs.getByText(/Baldur's Gate 3 wird auf .* erst synchronisiert/)).toHaveCount(0);
  await page.goto("/games/Baldur's%20Gate%203");
  const deck = devices(page).getByRole("listitem", { name: "Steam Deck" });
  await expect(deck.getByText("Nicht auf diesem Gerät")).toBeVisible();
  await expect(deck.getByText(/du musst nichts tun/)).toBeVisible();
});

test("a Switch game shows its name and what Ryujinx needs first", async ({ page }) => {
  await login(page, "/games");
  await page.getByRole("link", { name: "The Legend of Zelda: Tears of the Kingdom" }).click();
  await expect(
    page.getByRole("heading", { name: "The Legend of Zelda: Tears of the Kingdom", level: 1 }),
  ).toBeVisible();
  const living = devices(page).getByRole("listitem", { name: "Wohnzimmer-PC" });
  await expect(living.getByText("Eden", { exact: true })).toBeVisible();
  const deck = devices(page).getByRole("listitem", { name: "Steam Deck" });
  await expect(deck.getByText(/Starte das Spiel einmal in Ryujinx/)).toBeVisible();
});

test("a game's mode is chosen on its page", async ({ page }) => {
  await login(page, "/games/Hollow%20Knight");
  await page.getByRole("button", { name: "Spiel einstellen" }).click();
  const mode = page.getByRole("combobox", { name: "Modus" });
  await expect(mode).toHaveText("Nur sichern");
  await mode.click();
  await page.getByRole("option", { name: "Standard: Synchronisieren" }).click();
  await expect(mode).toHaveText("Standard: Synchronisieren");
  await page.reload();
  await page.getByRole("button", { name: "Spiel einstellen" }).click();
  await expect(page.getByRole("combobox", { name: "Modus" })).toHaveText("Standard: Synchronisieren");
});

test("the default mode is set in the settings", async ({ page }) => {
  await login(page, "/settings");
  const mode = page.getByRole("combobox", { name: "Standardmodus" });
  await expect(mode).toHaveText("Synchronisieren");
  await mode.click();
  // Reload only once the server has the new mode, or the page may still show the old one.
  const saved = page.waitForResponse(
    (r) => r.url().endsWith("/api/settings") && r.request().method() === "PUT",
  );
  await page.getByRole("option", { name: "Nur sichern" }).click();
  await saved;
  await page.reload();
  await expect(page.getByRole("combobox", { name: "Standardmodus" })).toHaveText("Nur sichern");
  await page.getByRole("combobox", { name: "Standardmodus" }).click();
  await page.getByRole("option", { name: "Synchronisieren" }).click();
  await expect(page.getByRole("combobox", { name: "Standardmodus" })).toHaveText("Synchronisieren");
});

test("game folders are set per device", async ({ page }) => {
  await login(page, "/devices");
  const living = page.getByRole("region", { name: "Wohnzimmer-PC" });
  await expect(living.getByText("Stellwerk")).toBeVisible();
  await expect(living.getByLabel("Spiele-Ordner")).toHaveCount(0);
  await living.getByRole("button", { name: "Verwalten" }).click();
  const dialog = page.getByRole("dialog", { name: "Wohnzimmer-PC verwalten" });
  const folders = dialog.getByLabel("Spiele-Ordner");
  await expect(folders).toHaveValue("~/Games");
  await folders.fill("~/Games\n/mnt/spiele");
  await dialog.getByRole("button", { name: "Ordner speichern" }).click();
  await expect(dialog.getByText("Gespeichert. Das Gerät sucht jetzt dort.")).toBeVisible();
  await page.reload();
  await page
    .getByRole("region", { name: "Wohnzimmer-PC" })
    .getByRole("button", { name: "Verwalten" })
    .click();
  await expect(page.getByRole("dialog").getByLabel("Spiele-Ordner")).toHaveValue("~/Games\n/mnt/spiele");
});

test("nothing is loaded on a PC that plays the game", async ({ page }) => {
  await login(page, "/games/Hades%20II");
  const target = page.getByRole("combobox", { name: "Ziel-PC" });
  const load = page.getByRole("button", { name: "Diese Version laden" });
  await target.click();
  await page.getByRole("option", { name: "auf Steam Deck" }).click();
  await expect(load).toBeDisabled();
  await expect(load).toHaveAccessibleDescription(/Auf Steam Deck läuft das Spiel gerade/);
  // The chosen PC stays when another version is looked at.
  await page.getByRole("list", { name: "Versionen" }).getByRole("button").first().click();
  await expect(target).toHaveText("auf Steam Deck");
  await target.click();
  await page.getByRole("option", { name: "auf Wohnzimmer-PC" }).click();
  await expect(load).toBeEnabled();
});

// Changes what the overview shows, so it runs last.
test("an overwritten save is shown, can be brought back and dismissed", async ({ page }) => {
  await login(page);
  const needs = await unfoldedNeeds(page);
  await expect(needs.getByText(/Bei Baldur's Gate 3 hat ein anderes Programm/)).toBeVisible();
  await page.getByRole("link", { name: "Baldur's Gate 3" }).first().click();
  const alert = page.getByRole("alert", { name: "Älterer Spielstand eingespielt" });
  await expect(
    alert.getByText(/Auf Arbeitszimmer wurde der Stand vom .* durch einen älteren ersetzt/),
  ).toBeVisible();
  // The Arbeitszimmer is switched off: the server says so instead of pretending.
  await alert.getByRole("button", { name: "Neueren Stand auf Arbeitszimmer zurückholen" }).click();
  await expect(alert.getByText("Das Gerät ist nicht verbunden")).toBeVisible();
  await alert.getByRole("button", { name: "Ausblenden" }).click();
  await expect(alert).toBeHidden();
  await page.goto("/");
  await expect((await unfoldedNeeds(page)).getByText(/Baldur's Gate 3/)).toHaveCount(0);
});

test("games show their cover from this server, others keep the tile with initials", async ({ page }) => {
  const outside: string[] = [];
  page.on("request", (r) => {
    if (!r.url().startsWith("http://127.0.0.1")) outside.push(r.url());
  });
  await login(page, "/games");
  const row = (name: string) => page.getByRole("row").filter({ has: page.getByRole("link", { name }) });
  const cover = row("Hades II").locator("[data-cover=image] img");
  await expect(cover).toHaveAttribute("src", "/api/games/Hades%20II/cover?v=1145350.svg");
  await expect.poll(() => cover.evaluate((img: HTMLImageElement) => img.naturalWidth)).toBeGreaterThan(0);
  await expect(row("Pixel Quest").locator("[data-cover=initials]")).toHaveText("PQ");
  await expect(
    row("The Legend of Zelda: Tears of the Kingdom").locator("[data-cover=initials]"),
  ).toBeVisible();
  await page.getByRole("link", { name: "Hades II" }).click();
  await expect(page.locator("header [data-cover=image]")).toBeVisible();
  expect(outside).toEqual([]);
});

test("the versions are a graph: a conflict forks from the common ancestor", async ({ page }) => {
  await login(page, "/games/Stardew%20Valley");
  const versions = page.getByRole("list", { name: "Versionen" });
  await expect(versions.getByRole("button")).not.toHaveCount(0);
  const ancestor = versions.getByRole("button").filter({ hasText: "Gemeinsamer Ursprung" });
  await expect(ancestor).toHaveCount(1);
  await expect(ancestor).toContainText("Arbeitszimmer");
  // Device and play time per version (the Wohnzimmer-PC's side of the fork).
  await expect(
    versions
      .getByRole("button")
      .filter({ hasText: "Wohnzimmer-PC" })
      .filter({ hasText: "1 h 05 min gespielt" }),
  ).toHaveCount(1);
  // Selecting a version still fills the panel next to it.
  await ancestor.click();
  await expect(ancestor).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("region", { name: /· Arbeitszimmer$/ })).toBeVisible();
});

test("a device is removed only from its dialog and after a question", async ({ page }) => {
  await login(page, "/devices");
  const office = page.getByRole("region", { name: "Arbeitszimmer" });
  await expect(office.getByRole("button", { name: "Gerät entfernen" })).toHaveCount(0);
  await office.getByRole("button", { name: "Verwalten" }).click();
  const dialog = page.getByRole("dialog", { name: "Arbeitszimmer verwalten" });
  await dialog.getByRole("button", { name: "Gerät entfernen" }).click();
  await expect(dialog.getByText(/^Arbeitszimmer entfernen\?/)).toBeVisible();
  await expect(dialog.getByRole("button", { name: "Abbrechen" })).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(dialog.getByRole("button", { name: "Gerät entfernen" })).toBeFocused();
  await page.keyboard.press("Escape");
  await expect(page.getByRole("region", { name: "Arbeitszimmer" })).toBeVisible();
});

test("activity is grouped by day, a burst of events carries one time", async ({ page }) => {
  await login(page, "/activity");
  const today = page.getByRole("region", { name: "Heute" });
  await expect(today).toBeVisible();
  const times = today.locator("time:visible");
  const all = today.locator("time");
  expect(await times.count()).toBeLessThan(await all.count());
});

test("long paths are shortened in the middle and can be copied whole", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await login(page, "/games/Hades%20II");
  const deck = devices(page).getByRole("listitem", { name: "Steam Deck" });
  const path = deck.locator("code[title]").first();
  const full = await path.getAttribute("title");
  expect(full).toContain("/run/media/deck/SD/Games/Hades II/prefix");
  await deck.getByRole("button", { name: "Pfad kopieren" }).first().click();
  await expect(deck.getByRole("button", { name: "Kopiert" }).first()).toBeVisible();
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(full);
});

test("a phone never scrolls sideways, also on game pages with long paths", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await login(page);
  for (const path of [
    "/",
    "/games/ELDEN%20RING",
    "/games/Hades%20II",
    "/games/Stardew%20Valley",
    "/devices",
    "/activity",
  ]) {
    await page.goto(path);
    await expect(page.getByRole("heading", { level: 1 })).toBeVisible();
    const [scroll, inner] = await page.evaluate(() => [
      document.documentElement.scrollWidth,
      window.innerWidth,
    ]);
    expect(scroll, path).toBeLessThanOrEqual(inner);
  }
});

test("the focused game in the table is visible", async ({ page }) => {
  await login(page, "/games");
  const link = page.getByRole("link", { name: "Hollow Knight" });
  await link.focus();
  await page.keyboard.press("Tab");
  await page.keyboard.press("Shift+Tab");
  const ring = await link.evaluate((el) => getComputedStyle(el, "::after").boxShadow);
  expect(ring).not.toBe("none");
});

test("the games show as a grid of covers, and the view survives a reload", async ({ page }) => {
  await login(page, "/games");
  const view = page.getByRole("group", { name: "Ansicht" });
  await expect(view.getByRole("button", { name: "Liste" })).toHaveAttribute("aria-pressed", "true");
  await view.getByRole("button", { name: "Raster" }).click();
  await expect(page).toHaveURL(/view=grid/);
  const grid = page.getByRole("list", { name: "Spiele" });
  await expect(grid.getByRole("link", { name: "Hollow Knight", exact: true })).toBeVisible();
  await expect(page.getByRole("table", { name: "Spiele" })).toHaveCount(0);
  await page.reload();
  await expect(view.getByRole("button", { name: "Raster" })).toHaveAttribute("aria-pressed", "true");
  await grid.getByRole("link", { name: "Hollow Knight", exact: true }).click();
  await expect(page.getByRole("heading", { name: "Hollow Knight", level: 1 })).toBeVisible();
});

test("the grid view stays after going back to the games from a game", async ({ page }) => {
  await login(page, "/games?view=grid");
  await page
    .getByRole("list", { name: "Spiele" })
    .getByRole("link", { name: "Hollow Knight", exact: true })
    .click();
  await page.getByRole("navigation", { name: "Brotkrumen" }).getByRole("link", { name: "Spiele" }).click();
  const view = page.getByRole("group", { name: "Ansicht" });
  await expect(view.getByRole("button", { name: "Raster" })).toHaveAttribute("aria-pressed", "true");
  await expect(page.getByRole("list", { name: "Spiele" })).toBeVisible();
});

test("the games sort by a column, also in the grid, and the order survives a reload", async ({ page }) => {
  await login(page, "/games");
  const table = page.getByRole("table", { name: "Spiele" });
  await expect(table.getByRole("columnheader", { name: "Status" })).toHaveAttribute("aria-sort", "ascending");
  const played = table.getByRole("columnheader", { name: "Letzte Version" });
  await played.getByRole("button").click();
  await expect(page).toHaveURL(/sort=played&dir=desc/);
  await expect(played).toHaveAttribute("aria-sort", "descending");
  await expect(table.getByRole("row").nth(1).getByRole("link")).toHaveText("Hades II");

  await page.getByRole("group", { name: "Ansicht" }).getByRole("button", { name: "Raster" }).click();
  await expect(page).toHaveURL(/view=grid/);
  await expect(page).toHaveURL(/sort=played/);
  await expect(page.getByRole("combobox", { name: "Sortieren nach" })).toHaveText("Letzte Version");
  const grid = page.getByRole("list", { name: "Spiele" });
  await expect(grid.getByRole("listitem").first().getByRole("link")).toHaveText("Hades II");
  await page.getByRole("button", { name: "Aufsteigend sortieren" }).click();
  await expect(page).toHaveURL(/dir=asc/);
  await expect(grid.getByRole("listitem").first().getByRole("link")).not.toHaveText("Hades II");

  await page.goto("/games");
  await expect(page.getByRole("button", { name: "Absteigend sortieren" })).toBeVisible();
});

test("a device is renamed, and back", async ({ page }) => {
  await login(page, "/devices");
  const rename = async (from: string, to: string) => {
    await page.getByRole("region", { name: from }).getByRole("button", { name: "Verwalten" }).click();
    const dialog = page.getByRole("dialog");
    await dialog.getByLabel("Name", { exact: true }).fill(to);
    await dialog.getByRole("button", { name: "Umbenennen" }).click();
    await expect(page.getByRole("dialog", { name: `${to} verwalten` })).toBeVisible();
    await page.keyboard.press("Escape");
  };
  await rename("Arbeitszimmer", "Büro");
  await expect(page.getByRole("heading", { name: "Büro" })).toBeVisible();
  await rename("Büro", "Arbeitszimmer");
});

test("a hidden game leaves the list and comes back", async ({ page }) => {
  const change = async (name: string) => {
    await page.goto("/games/Hollow%20Knight");
    await page.getByRole("button", { name: "Spiel einstellen" }).click();
    await page.getByRole("dialog").getByRole("button", { name }).click();
    await expect(page.getByRole("dialog").getByRole("button", { name })).toHaveCount(0);
  };
  await login(page, "/games");
  const row = page.getByRole("link", { name: "Hollow Knight" });
  await expect(row).toBeVisible();
  await change("Ausblenden");
  await page.goto("/games");
  await expect(page.getByRole("link", { name: "ELDEN RING" })).toBeVisible();
  await expect(row).toHaveCount(0);
  await page.getByRole("button", { name: "1 ausgeblendetes Spiel zeigen" }).click();
  await expect(row).toBeVisible();
  await change("Wieder zeigen");
  await page.goto("/games");
  await expect(row).toBeVisible();
});
