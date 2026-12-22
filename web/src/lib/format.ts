import { getLocale } from "@/paraglide/runtime";

const units: [Intl.RelativeTimeFormatUnit, number][] = [
  ["year", 365 * 24 * 3600],
  ["month", 30 * 24 * 3600],
  ["week", 7 * 24 * 3600],
  ["day", 24 * 3600],
  ["hour", 3600],
  ["minute", 60],
];

/** "vor 3 Minuten" / "3 minutes ago"; under a minute: "gerade eben" / "just now". */
export function relative(iso: string, now: Date = new Date()): string {
  const seconds = Math.round((new Date(iso).getTime() - now.getTime()) / 1000);
  const inWords = (value: number, unit: Intl.RelativeTimeFormatUnit, numeric: "always" | "auto") =>
    new Intl.RelativeTimeFormat(getLocale(), { numeric }).format(value, unit);
  for (const [unit, size] of units) {
    // Always a number: 47 hours are one full day, but not "yesterday".
    if (Math.abs(seconds) >= size) return inWords(Math.trunc(seconds / size), unit, "always");
  }
  return inWords(0, "minute", "auto");
}

/** The year only where it is not the current one, so an old version is not taken for a new one. */
const year = (at: Date, now: Date): Intl.DateTimeFormatOptions =>
  at.getFullYear() === now.getFullYear() ? {} : { year: "numeric" };

export function dateTime(iso: string, now: Date = new Date()): string {
  const at = new Date(iso);
  return new Intl.DateTimeFormat(getLocale(), {
    ...year(at, now),
    weekday: "short",
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  }).format(at);
}

/** "19:44" / "7:44 PM". */
export function clockTime(iso: string): string {
  return new Intl.DateTimeFormat(getLocale(), { hour: "2-digit", minute: "2-digit" }).format(new Date(iso));
}

/** "Mo., 14. Dez." / "Mon, Dec 14". */
export function dayName(iso: string, now: Date = new Date()): string {
  const at = new Date(iso);
  return new Intl.DateTimeFormat(getLocale(), {
    ...year(at, now),
    weekday: "short",
    day: "numeric",
    month: "short",
  }).format(at);
}

export function bytes(n: number): string {
  const fmt = new Intl.NumberFormat(getLocale(), { maximumFractionDigits: 1 });
  if (n < 1024) return `${n} B`;
  if (n < 1024 ** 2) return `${fmt.format(n / 1024)} KB`;
  if (n < 1024 ** 3) return `${fmt.format(n / 1024 ** 2)} MB`;
  return `${fmt.format(n / 1024 ** 3)} GB`;
}

export function duration(seconds: number): string {
  const minutes = Math.round(seconds / 60);
  const [h, m] = [Math.floor(minutes / 60), minutes % 60];
  return h > 0 ? `${h} h ${String(m).padStart(2, "0")} min` : `${m} min`;
}
