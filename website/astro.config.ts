// docs/ as a website at https://firsttris.github.io/spielstand/; most of it comes from
// @speicherstadt/docs (Speicherstadt/bausteine). .github/workflows/docs.yml publishes it.
import { docsConfig } from "@speicherstadt/docs";
import { defineConfig } from "astro/config";
import { footer } from "./src/footer.ts";
import { nav } from "./src/nav.ts";
import { DESCRIPTION, LANGUAGES, REPO, SITE, structuredData } from "./src/site.ts";

// The preview picture of a shared link (docs/screenshots, bun run screenshots in web/)
const preview = [
  ["og:image:width", "1440"],
  ["og:image:height", "900"],
  ["og:image:alt", "Spielstand: a game played on two PCs, both states side by side to continue with"],
] as const;

export default defineConfig(
  docsConfig({
    site: SITE,
    title: "Spielstand",
    description: DESCRIPTION,
    languages: LANGUAGES,
    // Indigo as before; as text 6.3:1 on white, 7:1 on black
    accent: { light: "#4f46e5", dark: "#818cf8" },
    repo: REPO,
    nav,
    footer,
    // "What it does" repeated the home page
    movedAnchors: { overview: { "what-it-does": "index#your-saves-on-every-pc" } },
    // What the old site served from docs/
    files: ["logo.svg", "screenshots/*.png"],
    previewImage: "screenshots/hero.png",
    structuredData,
    starlight: {
      logo: { src: "../docs/logo.svg" },
      head: preview.map(([property, content]) => ({ tag: "meta", attrs: { property, content } })),
      customCss: ["./src/styles/start.css"],
    },
  }),
);
