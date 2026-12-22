import type { GameSummary } from "@/bindings/GameSummary";
import { gameName } from "./game-name";
import { remember, remembered } from "./remembered";

/** The columns of the games list, in their order; the grid offers the same. */
export const sortKeys = ["name", "device", "played", "status"] as const;
export type SortKey = (typeof sortKeys)[number];
export type SortDir = "asc" | "desc";
export type GameSort = { key: SortKey; dir: SortDir };

/** The order without a choice: what needs you first, in the order of the status column, then by name. */
export const defaultSort: GameSort = { key: "status", dir: "asc" };

/** The direction a column starts with: the last played first, everything else from the top. */
export const firstDir = (key: SortKey): SortDir => (key === "played" ? "desc" : "asc");

/** A click on a column: the same column turns the order around, another one starts it. */
export const nextSort = (current: GameSort, key: SortKey): GameSort =>
  current.key === key ? { key, dir: current.dir === "asc" ? "desc" : "asc" } : { key, dir: firstDir(key) };

/** In the order the status badge picks them (components/status.tsx). */
const attention: ((g: GameSummary) => boolean)[] = [
  (g) => g.conflict,
  (g) => g.overwritten,
  (g) => g.stuck.length > 0,
  (g) => g.playingOn !== null,
  (g) => g.head === null,
  (g) => g.behind.length > 0,
];

const statusRank = (g: GameSummary): number => {
  const rank = attention.findIndex((needs) => needs(g));
  return rank === -1 ? attention.length : rank;
};

/** A game's value in a column; none sorts last in either direction. A game being played right now
 * was played last of all. */
const columnValue: Record<SortKey, (g: GameSummary) => string | number | undefined> = {
  name: gameName,
  device: (g) => g.headDeviceName ?? undefined,
  played: (g) =>
    g.playingOn !== null ? Number.POSITIVE_INFINITY : g.head ? Date.parse(g.head.createdAt) : undefined,
  status: statusRank,
};

const compare = (a: string | number, b: string | number): number =>
  typeof a === "string" && typeof b === "string" ? a.localeCompare(b) : Math.sign(Number(a) - Number(b)) || 0;

const byName = (a: GameSummary, b: GameSummary): number => gameName(a).localeCompare(gameName(b));

/** The games in the chosen order; equal ones by name. */
export function sortGames(games: readonly GameSummary[], sort: GameSort): GameSummary[] {
  const of = columnValue[sort.key];
  const sign = sort.dir === "asc" ? 1 : -1;
  return [...games].sort((a, b) => {
    const x = of(a);
    const y = of(b);
    if (x === undefined || y === undefined)
      return Number(x === undefined) - Number(y === undefined) || byName(a, b);
    return sign * compare(x, y) || byName(a, b);
  });
}

export const isSortKey = (value: unknown): value is SortKey => sortKeys.some((key) => key === value);

/** The order from the address (`?sort=played&dir=desc`), if it names one. */
export const sortFromSearch = (search: Record<string, unknown>): GameSort | undefined =>
  isSortKey(search.sort)
    ? {
        key: search.sort,
        dir: search.dir === "asc" || search.dir === "desc" ? search.dir : firstDir(search.sort),
      }
    : undefined;

const storageKey = "spielstand.games-sort";

/** The last chosen order, so links to the games without one keep it. */
export const rememberedSort = (): GameSort => {
  const [key, dir] = (remembered(storageKey) ?? "").split(":");
  return sortFromSearch({ sort: key, dir }) ?? defaultSort;
};

export const rememberSort = (sort: GameSort): void => remember(storageKey, `${sort.key}:${sort.dir}`);
