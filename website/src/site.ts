/** What the website says about itself, for astro.config.ts, the content collection and the check. */
export const SITE = "https://firsttris.github.io/spielstand";
export const REPO = "https://github.com/firsttris/spielstand";

export const LANGUAGES = { en: "English", de: "Deutsch" };

export const DESCRIPTION =
  "Self-hosted game save sync for Linux PCs and the Steam Deck, with versions, conflict handling and a web UI";

/** https://schema.org/SoftwareApplication on the start page: Spielstand as a free application */
const application = (lang: string, description: string) => ({
  "@context": "https://schema.org",
  "@type": "SoftwareApplication",
  name: "Spielstand",
  url: `${SITE}/${lang === "en" ? "" : `${lang}/`}`,
  description,
  applicationCategory: "UtilitiesApplication",
  operatingSystem: "Linux, SteamOS, Docker, Podman",
  inLanguage: lang,
  isAccessibleForFree: true,
  license: "https://www.gnu.org/licenses/agpl-3.0.html",
  downloadUrl: "https://hub.docker.com/r/tristanteu/spielstand",
  installUrl: `${SITE}/installation.html`,
  offers: { "@type": "Offer", price: "0", priceCurrency: "EUR" },
});

export const structuredData = {
  en: application("en", DESCRIPTION),
  de: application(
    "de",
    "Selbst gehosteter Spielstand-Abgleich für Linux-PCs und das Steam Deck, mit Versionen, Konflikterkennung und Web-Oberfläche",
  ),
};
