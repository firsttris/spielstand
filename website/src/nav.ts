import type { Nav } from "@speicherstadt/docs";

/**
 * The sidebar: file without .md, then its English and German name, also the title of a page without its own `title:`.
 * A new page in docs/ is added here.
 */
export const nav: Nav = [
  ["index", "Start", "Start"],
  ["overview", "Overview", "Übersicht"],
  ["installation", "Installation", "Installation"],
  ["how-it-works", "How syncing works", "So funktioniert der Abgleich"],
  ["ludusavi", "Coming from Ludusavi", "Umstieg von Ludusavi"],
  ["agent", "The agent", "Der Agent"],
  ["gaming-mode", "Gaming mode on the Steam Deck", "Gaming Mode auf dem Steam Deck"],
  ["windows", "Windows", "Windows"],
  ["custom-games", "Custom games and Claude Code", "Eigene Spiele und Claude Code"],
  ["emulators", "Switch emulators", "Switch-Emulatoren"],
  ["configuration", "Configuration", "Konfiguration"],
  ["recovery", "Backup and recovery", "Sicherung und Wiederherstellung"],
  ["development", "Development", "Entwicklung"],
];
