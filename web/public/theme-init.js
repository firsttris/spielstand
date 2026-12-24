// Applies the stored theme before the first paint, so a reload in a fixed theme does not flash the
// system's one. A classic blocking script in <head>; the key is the one of src/lib/theme.ts.
try {
  const theme = localStorage.getItem("spielstand-theme");
  if (theme === "light" || theme === "dark") {
    document.documentElement.dataset.theme = theme;
    for (const meta of document.querySelectorAll('meta[name="theme-color"]'))
      meta.media = meta.dataset.for === theme ? "all" : "not all";
  }
} catch {}
