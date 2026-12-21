import { MonitorIcon, MoonIcon, SunIcon } from "lucide-react";
import { useState } from "react";
import { applyTheme, loadTheme, saveTheme, type Theme } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";
import { getLocale, type Locale, locales, setLocale } from "@/paraglide/runtime";

// A row of toggle buttons, as in haul and namarr: the chosen one raised on a sunken track
const group = "m-0 inline-flex min-w-0 gap-0.5 rounded-md border border-line-2 bg-background p-0.5";
const segment = (on: boolean) =>
  cn(
    "inline-flex h-7 min-w-8 cursor-pointer items-center justify-center rounded-sm px-2 text-xs font-medium text-muted-foreground hover:text-strong focus-visible:outline-2 focus-visible:outline-ring pointer-coarse:h-9 pointer-coarse:min-w-10",
    on && "bg-active text-strong",
  );

/** DE | EN; Paraglide keeps the choice in a cookie and reloads the page in the new language. */
export function LanguageSwitch() {
  const current = getLocale();
  return (
    <fieldset className={group}>
      <legend className="sr-only">{m.language()}</legend>
      {locales.map((locale: Locale) => (
        <button
          key={locale}
          type="button"
          lang={locale}
          aria-pressed={current === locale}
          title={locale === "de" ? "Deutsch" : "English"}
          onClick={() => setLocale(locale)}
          className={cn(segment(current === locale), "font-mono uppercase")}
        >
          {locale}
        </button>
      ))}
    </fieldset>
  );
}

const themeOptions: { theme: Theme; label: () => string; Icon: typeof SunIcon }[] = [
  { theme: "auto", label: m.theme_auto, Icon: MonitorIcon },
  { theme: "light", label: m.theme_light, Icon: SunIcon },
  { theme: "dark", label: m.theme_dark, Icon: MoonIcon },
];

/** Auto | light | dark, next to the language and in the same style; kept in the browser. */
export function ThemeSwitch() {
  const [theme, setTheme] = useState(() => loadTheme(localStorage));
  const choose = (next: Theme) => {
    setTheme(next);
    saveTheme(localStorage, next);
    applyTheme(document.documentElement, next);
  };
  return (
    <fieldset className={group}>
      <legend className="sr-only">{m.theme()}</legend>
      {themeOptions.map(({ theme: option, label, Icon }) => (
        <button
          key={option}
          type="button"
          aria-pressed={theme === option}
          title={label()}
          onClick={() => choose(option)}
          className={segment(theme === option)}
        >
          <Icon className="size-3.5" aria-hidden="true" />
          <span className="sr-only">{label()}</span>
        </button>
      ))}
    </fieldset>
  );
}

/** Language and theme side by side: in the sidebar's foot, the bar on small screens and the login card. */
export function Switches({ className }: { className?: string }) {
  return (
    <div className={cn("flex flex-wrap gap-2", className)}>
      <LanguageSwitch />
      <ThemeSwitch />
    </div>
  );
}
