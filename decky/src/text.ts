import type { Answer, Conflict, Keep, Status } from "./agent";

export type Lang = "de" | "en";

export const langOf = (locale: string): Lang => (locale.toLowerCase().startsWith("de") ? "de" : "en");

const when = (lang: Lang, iso: string): string =>
  new Date(iso).toLocaleString(lang === "de" ? "de-DE" : "en-GB", {
    weekday: "short",
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });

const de = {
  loading: "Wird geladen …",
  state: "Zustand",
  conflicts: "Auf zwei Geräten gespielt",
  sync: "Jetzt synchronisieren",
  syncing: "Synchronisiert …",
  synced: "Abgleich fertig",
  answered: "Erledigt",
  offline: "Server nicht erreichbar. Neue Stände warten hier.",
  games: (n: number) => (n === 1 ? "1 Spiel" : `${n} Spiele`),
  pending: (n: number) => (n === 1 ? "1 Stand wartet auf den Upload" : `${n} Stände warten auf den Upload`),
  current: "Alles hochgeladen",
  mine: "Stand dieses Geräts behalten",
  theirs: (device: string) => `Stand von ${device} laden`,
  saved: (at: string) => `gesichert ${at}`,
  sure: (game: string) => `${game}: Welcher Stand gilt?`,
  mineMeans:
    "Der Stand dieses Geräts wird auf allen Geräten der aktuelle. Der andere bleibt als Version erhalten.",
  theirsMeans: (device: string) =>
    `Der Stand von ${device} wird hier geladen. Der Stand dieses Geräts bleibt als Version erhalten.`,
  cancel: "Abbrechen",
  missing:
    "Der Spielstand-Agent ist auf diesem Gerät nicht installiert. Kopple es im Desktop-Modus über die Web-UI.",
  old: "Der Spielstand-Agent ist zu alt für dieses Plugin. Aktualisiere ihn in der Web-UI.",
  timeout: "Das hat zu lange gedauert und wurde beendet. Es ist nichts verloren.",
  failed: "Das hat nicht geklappt.",
};

const en: typeof de = {
  loading: "Loading …",
  state: "Status",
  conflicts: "Played on two devices",
  sync: "Sync now",
  syncing: "Syncing …",
  synced: "Sync finished",
  answered: "Done",
  offline: "The server is not reachable. New states wait here.",
  games: (n) => (n === 1 ? "1 game" : `${n} games`),
  pending: (n) => (n === 1 ? "1 state waits for its upload" : `${n} states wait for their upload`),
  current: "Everything is uploaded",
  mine: "Keep this device's state",
  theirs: (device) => `Load the state of ${device}`,
  saved: (at) => `saved ${at}`,
  sure: (game) => `${game}: which state counts?`,
  mineMeans: "This device's state becomes the current one on every device. The other one stays a version.",
  theirsMeans: (device) => `The state of ${device} is loaded here. This device's state stays a version.`,
  cancel: "Cancel",
  missing: "The Spielstand agent is not installed on this device. Pair it in desktop mode with the web UI.",
  old: "The Spielstand agent is too old for this plugin. Update it in the web UI.",
  timeout: "That took too long and was ended. Nothing is lost.",
  failed: "That did not work.",
};

export const texts = { de, en };

export const nameOf = (conflict: Conflict): string => conflict.title ?? conflict.game;

export const otherOf = (conflict: Conflict): string => conflict.theirs.deviceName ?? conflict.theirs.device;

/** The lines on the state of this device. */
export function stateLines(lang: Lang, status: Status): { label: string; detail: string } {
  const t = texts[lang];
  const upload = status.pending > 0 ? t.pending(status.pending) : t.current;
  return {
    label: `${status.device} · ${t.games(status.games)}`,
    detail: status.online ? upload : status.pending > 0 ? `${t.offline} ${upload}.` : t.offline,
  };
}

/** One of the two states of a conflict: the button's text and when that state was saved. */
export function choice(lang: Lang, conflict: Conflict, keep: Keep): { label: string; saved: string } {
  const t = texts[lang];
  const at = keep === "mine" ? conflict.mineAt : conflict.theirs.createdAt;
  return {
    label: keep === "mine" ? t.mine : t.theirs(otherOf(conflict)),
    saved: at ? t.saved(when(lang, at)) : "",
  };
}

/** What choosing it does, for the question before it. */
export const means = (lang: Lang, conflict: Conflict, keep: Keep): string =>
  keep === "mine" ? texts[lang].mineMeans : texts[lang].theirsMeans(otherOf(conflict));

/** Why something did not work: the agent's own words where it has some. */
export function trouble(lang: Lang, answer: Answer): string {
  const t = texts[lang];
  if (answer.problem === "failed" || answer.problem === null) return answer.text || t.failed;
  return t[answer.problem];
}
