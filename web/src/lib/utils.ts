import { type ClassValue, clsx } from "clsx";
import { twMerge } from "tailwind-merge";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}

/** Two letters for a game tile, e.g. "Baldur's Gate 3" → "BG". */
export function initials(title: string): string {
  const words = title
    .replace(/[^\p{L}\p{N} ]/gu, " ")
    .split(/\s+/)
    .filter(Boolean);
  const letters =
    words.length > 1 ? `${words[0]?.[0] ?? ""}${words[1]?.[0] ?? ""}` : (words[0]?.slice(0, 2) ?? "?");
  return letters.toUpperCase();
}

/** A stable tile colour per game: muted mid-tones that sit on the neutral greys in dark and light. */
export function tileColor(title: string): string {
  const palette = ["#d6a19c", "#d4bf8a", "#9cc4a2", "#d6a983", "#9ab6d2", "#b1a6cf", "#cf9fbb", "#8ec1ba"];
  let hash = 0;
  for (const c of title) hash = (hash * 31 + (c.codePointAt(0) ?? 0)) >>> 0;
  return palette[hash % palette.length] ?? "#bcc0c7";
}
