import { describe, expect, it } from "vitest";
import { applyTheme, loadTheme, parseTheme, saveTheme } from "./theme";

const memory = (): Storage => {
  const items = new Map<string, string>();
  return {
    getItem: (k) => items.get(k) ?? null,
    setItem: (k, v) => void items.set(k, v),
    removeItem: (k) => void items.delete(k),
    clear: () => items.clear(),
    key: () => null,
    get length() {
      return items.size;
    },
  };
};

const blocked = (): Storage => ({
  ...memory(),
  getItem: () => {
    throw new Error("blocked");
  },
  setItem: () => {
    throw new Error("blocked");
  },
});

describe("theme", () => {
  it("follows the system until a theme is chosen", () => {
    expect(loadTheme(memory())).toBe("auto");
    expect(parseTheme("sepia")).toBe("auto");
  });

  it("keeps the chosen theme", () => {
    const storage = memory();
    saveTheme(storage, "light");
    expect(loadTheme(storage)).toBe("light");
  });

  it("falls back to the system when site data is blocked", () => {
    const storage = blocked();
    expect(() => saveTheme(storage, "dark")).not.toThrow();
    expect(loadTheme(storage)).toBe("auto");
  });

  it("sets data-theme on the root, also for auto", () => {
    const root = document.createElement("html");
    applyTheme(root, "dark");
    expect(root.dataset.theme).toBe("dark");
    applyTheme(root, "auto");
    expect(root.dataset.theme).toBe("auto");
  });
});
