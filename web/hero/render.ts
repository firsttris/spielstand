// Renders hero.html light and dark into docs/hero-light.png and docs/hero-dark.png (1280 × 360 at
// 2×), as Haben does (github.com/Speicherstadt/haben, scripts/hero/render.mjs). Stops when anything
// sticks out of the picture or overflows. Run: bun run hero
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { chromium } from "@playwright/test";

const width = 1280;
const height = 360;
const here = path.dirname(fileURLToPath(import.meta.url));
const docs = path.resolve(here, "../../docs");

const browser = await chromium.launch({ executablePath: process.env.PLAYWRIGHT_CHROMIUM || undefined });
try {
  for (const [name, hash] of [
    ["light", ""],
    ["dark", "#dark"],
  ]) {
    // A new page runs the inline script again for the hash variant.
    const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2 });
    const errors: string[] = [];
    page.on("pageerror", (error) => errors.push(error.message));
    page.on("requestfailed", (request) => errors.push(`Failed to load: ${request.url()}`));
    await page.goto(`${pathToFileURL(path.join(here, "hero.html")).href}${hash}`);
    await page.evaluate(() => document.fonts.ready);
    const problems = await page.evaluate(
      ([w, h]) => {
        const found: string[] = [];
        for (const element of document.querySelectorAll("body, main, main *")) {
          const rect = element.getBoundingClientRect();
          if (rect.left < 0 || rect.top < 0 || rect.right > w || rect.bottom > h) {
            found.push(`Outside the picture: ${element.tagName}.${element.className}`);
          }
          // Large type pokes a few pixels out of its line box with descenders, without being cut off
          if (
            element.scrollWidth > element.clientWidth + 4 ||
            element.scrollHeight > element.clientHeight + 4
          ) {
            found.push(`Overflow: ${element.tagName}.${element.className}`);
          }
        }
        return found;
      },
      [width, height],
    );
    if (errors.length || problems.length) throw new Error([...errors, ...problems].join("\n"));
    const target = path.join(docs, `hero-${name}.png`);
    await page.screenshot({ path: target, type: "png" });
    console.log("Written:", target);
    await page.close();
  }
} finally {
  await browser.close();
}
