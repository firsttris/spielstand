import type { Footer } from "@speicherstadt/docs";
import { REPO } from "./site.ts";

export const footer: Footer = {
  claim: {
    en: "Game save sync for Linux PCs and the Steam Deck, self-hosted.",
    de: "Spielstände auf Linux-PCs und dem Steam Deck abgleichen, selbst gehostet.",
  },
  columns: [
    {
      title: { en: "Project", de: "Projekt" },
      links: [{ label: { en: "Source on GitHub", de: "Quellcode auf GitHub" }, href: REPO }],
    },
  ],
  legal: {
    text: { en: "Spielstand by Tristan Teufel · AGPL-3.0", de: "Spielstand von Tristan Teufel · AGPL-3.0" },
    links: [{ label: { en: "Commercial license via teufel-it.de", de: "Kommerzielle Lizenz über teufel-it.de" }, href: "https://teufel-it.de" }],
  },
};
