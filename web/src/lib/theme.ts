/** Auto follows the system; light and dark are fixed. */
export type Theme = "auto" | "light" | "dark";

export const themes: readonly Theme[] = ["auto", "light", "dark"];

// public/theme-init.js reads the same key before the first paint
const key = "spielstand-theme";

/** Anything unknown, including nothing stored yet, means "follow the system". */
export function parseTheme(value: string | null): Theme {
  return themes.find((theme) => theme === value) ?? "auto";
}

// Storage can throw (blocked site data); the theme is a convenience, so that is not an error.
export function loadTheme(storage: Storage): Theme {
  try {
    return parseTheme(storage.getItem(key));
  } catch {
    return "auto";
  }
}

export function saveTheme(storage: Storage, theme: Theme): void {
  try {
    storage.setItem(key, theme);
  } catch {}
}

/** The tokens of @firsttris/design pick their colours by `data-theme`; "auto" lets the browser follow the system. */
export function applyTheme(root: HTMLElement, theme: Theme): void {
  root.dataset.theme = theme;
  // The browser's own bar follows: it takes the first theme-color whose media query holds.
  for (const meta of root.querySelectorAll<HTMLMetaElement>('meta[name="theme-color"]')) {
    const own = meta.dataset.for;
    meta.media = theme === "auto" ? `(prefers-color-scheme: ${own})` : own === theme ? "all" : "not all";
  }
}

// One source of truth for every switch on the page (the shell shows one on small and one on large
// screens): the attribute on <html>, with listeners told when it changes.
const listeners = new Set<() => void>();

export function subscribeTheme(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

export function currentTheme(root: HTMLElement = document.documentElement): Theme {
  return parseTheme(root.dataset.theme ?? null);
}

/** Keeps the choice, shows it and tells every switch. */
export function chooseTheme(
  theme: Theme,
  storage: Storage = localStorage,
  root: HTMLElement = document.documentElement,
): void {
  saveTheme(storage, theme);
  applyTheme(root, theme);
  for (const listener of listeners) listener();
}
