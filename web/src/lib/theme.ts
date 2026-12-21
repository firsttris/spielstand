/** Auto follows the system; light and dark are fixed. */
export type Theme = "auto" | "light" | "dark";

export const themes: readonly Theme[] = ["auto", "light", "dark"];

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
}
