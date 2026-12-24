import { describe, expect, it } from "vitest";
import {
  applyTheme,
  chooseTheme,
  currentTheme,
  loadTheme,
  parseTheme,
  saveTheme,
  subscribeTheme,
} from "./theme";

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

  it("colours the browser's bar by the chosen theme, and by the system for auto", () => {
    const root = document.createElement("html");
    root.innerHTML = `<meta name="theme-color" data-for="light"><meta name="theme-color" data-for="dark">`;
    const media = () => [...root.querySelectorAll("meta")].map((meta) => meta.media);
    applyTheme(root, "dark");
    expect(media()).toEqual(["not all", "all"]);
    applyTheme(root, "auto");
    expect(media()).toEqual(["(prefers-color-scheme: light)", "(prefers-color-scheme: dark)"]);
  });

  it("tells every subscriber when a theme is chosen, and reads it back from the root", () => {
    const root = document.createElement("html");
    const storage = memory();
    let calls = 0;
    const stop = subscribeTheme(() => calls++);
    chooseTheme("light", storage, root);
    expect(currentTheme(root)).toBe("light");
    expect(loadTheme(storage)).toBe("light");
    expect(calls).toBe(1);
    stop();
    chooseTheme("dark", storage, root);
    expect(calls).toBe(1);
  });
});
