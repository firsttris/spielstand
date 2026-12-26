import { expect, test } from "@playwright/test";
import { login, unfoldedNeeds } from "./helpers";

test("a wrong password is refused", async ({ page }) => {
  await page.goto("/");
  await expect(page).toHaveURL(/\/login$/);
  await page.getByLabel("Passwort").fill("falsch-falsch");
  await page.getByRole("button", { name: "Anmelden" }).click();
  await expect(page.getByRole("alert")).toHaveText("Das Passwort stimmt nicht.");
});

test("the overview shows the games and the open conflict", async ({ page }) => {
  await login(page);
  await expect(page.getByRole("heading", { name: "Übersicht" })).toBeVisible();
  await expect(page.getByText("2 von 3 Geräten online · 13 Versionen")).toBeVisible();
  const needs = await unfoldedNeeds(page);
  await expect(needs.getByText(/Stardew Valley wurde auf zwei PCs gespielt/)).toBeVisible();
  await expect(needs.getByRole("link", { name: "Stand wählen" })).toHaveAttribute(
    "href",
    "/games/Stardew%20Valley",
  );
  // Two older agents are one row, without the warning colour, and lead to the devices.
  await expect(needs.getByText(/^Für Wohnzimmer-PC, Arbeitszimmer gibt es Agent \d/)).toBeVisible();
  await expect(needs.getByRole("link", { name: "Zu den Geräten" })).toHaveAttribute("href", "/devices");
  // On the Steam Deck nobody knows yet which prefix it is; its page asks.
  await expect(needs.getByText(/Hollow Knight wird auf Steam Deck erst synchronisiert/)).toBeVisible();
  await expect(needs.getByRole("link", { name: "Klären" }).first()).toHaveAttribute(
    "href",
    /\/games\/(Hollow%20Knight|Switch)/,
  );
  const games = page.getByRole("table", { name: "Spiele" });
  for (const game of ["ELDEN RING", "Hades II", "Stardew Valley", "Hollow Knight", "Baldur's Gate 3"]) {
    await expect(games.getByRole("link", { name: game, exact: true })).toBeVisible();
  }
  await expect(games.getByText("Läuft auf Steam Deck")).toBeVisible();
});

test("what needs you is open with a conflict, and stays folded once folded", async ({ page }) => {
  await login(page);
  const card = page.getByRole("region", { name: "Braucht dich" });
  const toggle = card.getByRole("button", { name: /^Braucht dich \d+$/ });
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  const count = Number((await toggle.textContent())?.match(/\d+/)?.[0]);
  await expect(card.getByRole("listitem")).toHaveCount(count);

  await toggle.click();
  await expect(card.getByRole("listitem")).toHaveCount(0);
  await page.reload();
  await expect(toggle).toHaveAttribute("aria-expanded", "false");
  await expect(card.getByRole("listitem")).toHaveCount(0);
});

test("the sidebar shows the server's version, linked to its release notes", async ({ page }) => {
  await login(page);
  const version = page.getByRole("complementary").getByRole("link", { name: /^Version \d+\.\d+\.\d+/ });
  await expect(version).toBeVisible();
  await expect(version).toHaveAttribute("href", /github\.com\/firsttris\/spielstand\/releases\/tag\/v\d/);
});

test("searching narrows the game list", async ({ page }) => {
  await login(page, "/games");
  await page.getByPlaceholder("Spiel suchen …").fill("hollow");
  const games = page.getByRole("table", { name: "Spiele" });
  await expect(games.getByRole("link")).toHaveCount(1);
  await expect(games.getByRole("link", { name: "Hollow Knight" })).toBeVisible();
});

test("devices show who is online and what is played", async ({ page }) => {
  await login(page, "/devices");
  const deck = page.getByRole("region", { name: "Steam Deck" });
  await expect(deck.getByText("Spielt", { exact: true })).toBeVisible();
  await expect(deck.getByText(/Hades II · seit/)).toBeVisible();
  await expect(page.getByRole("region", { name: "Wohnzimmer-PC" }).getByText("Online")).toBeVisible();
  await expect(page.getByRole("region", { name: "Arbeitszimmer" }).getByText("Offline")).toBeVisible();
});

test("an older agent is updated with a click, one that cannot do it shows the command", async ({ page }) => {
  await login(page, "/devices");
  const living = page.getByRole("region", { name: "Wohnzimmer-PC" });
  await expect(living.getByText(/0\.1\.2 → \d+\.\d+\.\d+/)).toBeVisible();
  await living.getByRole("button", { name: "Aktualisieren" }).click();
  await expect(living.getByText(/Wird aktualisiert/)).toBeVisible();

  const office = page.getByRole("region", { name: "Arbeitszimmer" });
  await expect(office.getByText(/0\.1\.0 → \d+\.\d+\.\d+/)).toBeVisible();
  await office.getByRole("button", { name: "Update-Befehl" }).click();
  await expect(page.getByRole("dialog").locator("code")).toHaveText(
    /^curl -fsSL http:\/\/127\.0\.0\.1:\d+\/install\.sh \| sh$/,
  );
  await page.keyboard.press("Escape");
  await expect(page.getByRole("region", { name: "Steam Deck" }).getByText("→")).toHaveCount(0);
});

test("the lines of the device cards are level and the same on every card", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await login(page, "/devices");
  const lines = (name: string) =>
    page
      .getByRole("region", { name })
      .locator("dt")
      .evaluateAll((all) =>
        all.map((line) => `${line.textContent} ${Math.round(line.getBoundingClientRect().top)}`),
      );
  await expect(page.getByRole("region", { name: "Steam Deck" })).toBeVisible();
  const first = await lines("Steam Deck");
  expect(first.map((line) => line.split(" ")[0])).toEqual([
    "Gerade",
    "Konflikte",
    "Agent",
    "Gesehen",
    "System",
  ]);
  expect(await lines("Wohnzimmer-PC")).toEqual(first);
  expect(await lines("Arbeitszimmer")).toEqual(first);
});

test("pairing shows a one-line install command and the update without a code", async ({ page, request }) => {
  await login(page, "/devices");
  await page.getByRole("button", { name: "Gerät hinzufügen" }).click();
  const dialog = page.getByRole("dialog", { name: "Neues Gerät koppeln" });
  const [command, update] = [dialog.locator("code").first(), dialog.locator("code").last()];
  await expect(command).toContainText(/curl -fsSL http:\/\/127\.0\.0\.1:\d+\/install\.sh \| sh -s -- \S+/);
  await expect(update).toHaveText(/^curl -fsSL http:\/\/127\.0\.0\.1:\d+\/install\.sh \| sh$/);
  await expect(dialog.getByText("Warte auf das neue Gerät …")).toBeVisible();

  await dialog.getByRole("tab", { name: "Windows" }).click();
  const irm = "& ([scriptblock]::Create((irm http://127.0.0.1:";
  await expect(dialog.locator("code").first()).toContainText(irm);
  await expect(dialog.locator("code").last()).toHaveText(/\/install\.ps1\)\)\)$/);
  expect(await (await request.get("/install.ps1")).text()).toContain("spielstand-agent");

  const script = await request.get("/install.sh");
  expect(script.ok()).toBeTruthy();
  expect(await script.text()).toContain("spielstand-agent");
});

test("pairing is over once a PC used the code", async ({ page, request }) => {
  await login(page, "/devices");
  await page.getByRole("button", { name: "Gerät hinzufügen" }).click();
  const dialog = page.getByRole("dialog", { name: "Neues Gerät koppeln" });
  const command = dialog.locator("code").first();
  await expect(command).toContainText("sh -s -- ");
  await expect(dialog.getByRole("status")).toContainText("Warte auf das neue Gerät");
  const code = (await command.textContent())?.split(" ").at(-1);
  const pc = {
    code,
    name: "Dachboden",
    hostname: "attic",
    os: "linux",
    agentVersion: "0.1.0",
    previous: null,
  };
  const paired = await request.post("/api/agent/pair", { data: pc });
  expect(paired.ok()).toBeTruthy();
  await expect(dialog.getByRole("status")).toHaveText("Dachboden ist gekoppelt.");
  // Other tests count the devices.
  await dialog.getByRole("button", { name: "Schließen" }).click();
  const { deviceId } = await paired.json();
  const csrf = { "x-spielstand-csrf": "1" };
  expect((await page.request.delete(`/api/devices/${deviceId}`, { headers: csrf })).ok()).toBeTruthy();
});

test("an older version can be loaded on a connected PC", async ({ page }) => {
  await login(page, "/games/ELDEN%20RING");
  await expect(page.getByRole("heading", { name: "ELDEN RING", level: 1 })).toBeVisible();
  await expect(page.getByText("4 Versionen", { exact: false })).toBeVisible();
  await expect(page.getByText(/Alle PCs spielen danach mit diesem Stand weiter/)).toBeVisible();
  await page.getByRole("button", { name: "Diese Version laden" }).click();
  await expect(page.getByText(/An .+ geschickt/)).toBeVisible();
});

test("a version can be named and kept", async ({ page }) => {
  await login(page, "/games/Hollow%20Knight");
  await page.getByLabel("Name dieser Version").fill("Vor dem Endboss");
  await page.getByRole("button", { name: "Speichern" }).click();
  await page.getByRole("button", { name: "Behalten" }).click();
  await expect(page.getByRole("button", { name: "Nicht mehr behalten" })).toBeVisible();
  await page.reload();
  await expect(page.getByText("Vor dem Endboss").first()).toBeVisible();
});

test("the language can be switched", async ({ page }) => {
  await login(page, "/settings");
  const language = page.getByRole("group", { name: "Sprache" });
  await expect(language.getByRole("button", { name: "de" })).toHaveAttribute("aria-pressed", "true");
  await language.getByRole("button", { name: "en" }).click();
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
  await page.getByRole("group", { name: "Language" }).getByRole("button", { name: "de" }).click();
  await expect(page.getByRole("heading", { name: "Einstellungen" })).toBeVisible();
});

test("the colour scheme can be chosen and is kept", async ({ page }) => {
  await login(page);
  const html = page.locator("html");
  await expect(html).toHaveAttribute("data-theme", "auto");
  const theme = page.getByRole("group", { name: "Farbschema" });
  await theme.getByRole("button", { name: "Dunkel" }).click();
  await expect(html).toHaveAttribute("data-theme", "dark");
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(15, 17, 19)");
  await page.reload();
  await expect(html).toHaveAttribute("data-theme", "dark");
  await expect(theme.getByRole("button", { name: "Dunkel" })).toHaveAttribute("aria-pressed", "true");
  await theme.getByRole("button", { name: "Hell" }).click();
  await expect(page.locator("body")).toHaveCSS("background-color", "rgb(245, 246, 248)");
  await theme.getByRole("button", { name: "Wie das System" }).click();
  await expect(html).toHaveAttribute("data-theme", "auto");
});

test("the theme switch shown after a resize shows the chosen theme", async ({ page }) => {
  await page.setViewportSize({ width: 1400, height: 900 });
  await login(page);
  await page.getByRole("group", { name: "Farbschema" }).getByRole("button", { name: "Dunkel" }).click();
  await page.setViewportSize({ width: 800, height: 900 });
  await expect(
    page.getByRole("group", { name: "Farbschema" }).getByRole("button", { name: "Dunkel" }),
  ).toHaveAttribute("aria-pressed", "true");
});

test("the sidebar runs the whole page down and its entries stay in view", async ({ page }) => {
  await page.setViewportSize({ width: 1400, height: 500 });
  await login(page, "/devices");
  const aside = page.getByRole("complementary");
  await expect(page.getByText("Wohnzimmer-PC").first()).toBeVisible();
  await expect.poll(() => page.evaluate(() => document.documentElement.scrollHeight)).toBeGreaterThan(800);
  const pageHeight = await page.evaluate(() => document.documentElement.scrollHeight);
  expect((await aside.boundingBox())?.height).toBeGreaterThan(pageHeight - 1);
  await page.mouse.wheel(0, pageHeight);
  await expect(page.getByRole("link", { name: "Geräte" })).toBeInViewport();
});

test("logging out from the sidebar leads to the login", async ({ page }) => {
  await login(page);
  await page.getByRole("button", { name: "Abmelden" }).click();
  await expect(page.getByLabel("Passwort")).toBeVisible();
});

test("the chooser compares both states from where they split", async ({ page }) => {
  await login(page, "/games/Stardew%20Valley");
  const chooser = page.getByRole("region", { name: "Auf zwei PCs gespielt" });
  await expect(
    chooser.getByText(/Beide sind aus dem Stand vom .* auf Arbeitszimmer entstanden/),
  ).toBeVisible();
  const office = chooser.getByRole("region", { name: "Arbeitszimmer" });
  await expect(office.getByText("45 min in 1 Version")).toBeVisible();
  await expect(
    chooser.getByRole("region", { name: "Wohnzimmer-PC" }).getByText("1 h 05 min in 1 Version"),
  ).toBeVisible();
  // Each PC played its own farm; the preferences are the same on both, so they are not listed.
  const files = chooser.getByRole("table");
  await expect(files.getByRole("row")).toHaveCount(3);
  await expect(files.getByRole("row", { name: /Anna_287311455/ }).getByText("geändert")).toBeVisible();
  await expect(files.getByText("auf mehreren PCs geändert")).toBeHidden();
  await expect(chooser.getByRole("region", { name: "Beide behalten" })).toBeVisible();
});

test("on a phone a conflict shows what every PC did to each file", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await login(page, "/games/Stardew%20Valley");
  const table = page.getByRole("region", { name: "Auf zwei PCs gespielt" }).getByRole("table");
  await expect(table).toBeVisible();
  const cut = await table.evaluate((t) => {
    const frame = t.parentElement ?? t;
    return frame.scrollWidth - frame.clientWidth;
  });
  expect(cut).toBeLessThanOrEqual(0);
});

test("the versions call both states of a conflict the same, none the current one", async ({ page }) => {
  await login(page, "/games/Stardew%20Valley");
  const versions = page.getByRole("list", { name: "Versionen" });
  await expect(versions.getByText("Stand von Arbeitszimmer")).toBeVisible();
  await expect(versions.getByText("Stand von Wohnzimmer-PC")).toBeVisible();
  await expect(versions.getByText(/^(Aktueller Stand|Zweig)$/)).toHaveCount(0);
  await expect(page.getByText("Stand zur Wahl")).toHaveCount(2);
});

test("a PC that is behind is called so in the list, on the game's page and in its head", async ({ page }) => {
  await login(page, "/games");
  // Other tests load versions of it, so either PC can be the one behind.
  const status = page.getByRole("row", { name: "ELDEN RING" }).getByText(/^Hinterher: /);
  const device = (await status.textContent())?.replace("Hinterher: ", "");
  await page.getByRole("link", { name: "ELDEN RING" }).click();
  await expect(page.getByText("1 Gerät hinterher")).toBeVisible();
  await expect(page.getByRole("listitem", { name: device }).getByText("Hinterher")).toBeVisible();
});

// Changes the data the other tests look at, so it runs last.
test("keeping both ends the conflict, and a choice made on the old view is refused", async ({
  page,
  context,
}) => {
  await login(page, "/games/Stardew%20Valley");
  await expect(page.getByText("Auf zwei PCs gespielt")).toBeVisible();
  // Meanwhile both are kept in another tab: this tab's choice is refused, not applied.
  const other = await context.newPage();
  await other.goto("/games/Stardew%20Valley");
  await other.getByRole("button", { name: "Beide behalten" }).click();
  await expect(other.getByText("Auf zwei PCs gespielt")).toBeHidden();
  await expect(other.getByText("Beide Stände behalten").first()).toBeVisible();
  await page.getByRole("button", { name: "Mit diesem Stand weiterspielen" }).first().click();
  await expect(page.getByText(/Inzwischen hat sich der Stand geändert/)).toBeVisible();
  await expect(page.getByText("Auf zwei PCs gespielt")).toBeHidden();
  await page.goto("/");
  const needs = await unfoldedNeeds(page);
  await expect(needs.getByText(/wurde auf zwei PCs gespielt/)).toHaveCount(0);
});

test("the settings are split into tabs, and the open tab survives a reload", async ({ page }) => {
  await login(page, "/settings");
  const tabs = page.getByRole("tablist", { name: "Bereiche der Einstellungen" });
  await expect(tabs.getByRole("tab", { name: "Allgemein" })).toHaveAttribute("aria-selected", "true");
  await expect(page.getByRole("heading", { name: "Standardmodus" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Offsite-Spiegel" })).toHaveCount(0);

  await tabs.getByRole("tab", { name: "Daten" }).click();
  await expect(page).toHaveURL(/tab=data/);
  await expect(page.getByRole("heading", { name: "Offsite-Spiegel" })).toBeVisible();
  await expect(page.getByRole("heading", { name: "Standardmodus" })).toHaveCount(0);
  await page.reload();
  await expect(tabs.getByRole("tab", { name: "Daten" })).toHaveAttribute("aria-selected", "true");

  await tabs.getByRole("tab", { name: "Spiele" }).click();
  await expect(page.getByRole("heading", { name: "Eigene Spiele" })).toBeVisible();
});

test("what is typed in a settings tab is still there after a look at another tab", async ({ page }) => {
  await login(page, "/settings?tab=games");
  const tabs = page.getByRole("tablist", { name: "Bereiche der Einstellungen" });
  await page.getByLabel("Name des Spiels").fill("Tiny Farm");
  await tabs.getByRole("tab", { name: "Daten" }).click();
  await page.getByLabel("Ludusavi-Backup-Ordner oder rclone-Ziel").fill("gdrive:ludusavi-backup");
  await tabs.getByRole("tab", { name: "Spiele" }).click();
  await expect(page.getByLabel("Name des Spiels")).toHaveValue("Tiny Farm");
  await tabs.getByRole("tab", { name: "Daten" }).click();
  await expect(page.getByLabel("Ludusavi-Backup-Ordner oder rclone-Ziel")).toHaveValue(
    "gdrive:ludusavi-backup",
  );
});

test.describe("on a phone", () => {
  test.use({ viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true });

  test("language, colour scheme, version and logout are a finger high", async ({ page }) => {
    await login(page);
    const foot = page.getByRole("contentinfo");
    const targets = [
      ...(await foot.getByRole("group", { name: "Sprache" }).getByRole("button").all()),
      ...(await foot.getByRole("group", { name: "Farbschema" }).getByRole("button").all()),
      foot.getByRole("link", { name: /^Version/ }),
      foot.getByRole("button", { name: "Abmelden" }),
    ];
    expect(targets.length).toBe(7);
    for (const target of targets) {
      expect((await target.boundingBox())?.height, (await target.textContent()) ?? "").toBeGreaterThanOrEqual(
        44,
      );
    }
  });
});
