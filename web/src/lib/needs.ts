import type { Device } from "@/bindings/Device";
import type { GameSummary } from "@/bindings/GameSummary";
import type { MirrorStatus } from "@/bindings/MirrorStatus";

/** Something on the overview only the person can settle. */
export type Need =
  | { kind: "conflict"; game: GameSummary }
  | { kind: "overwritten"; game: GameSummary }
  /** Nothing is loaded on some devices until a question is answered or a failure looked at. */
  | { kind: "stuck"; game: GameSummary }
  /** Agents older than the server, all in one: nothing is in danger. Never empty. */
  | { kind: "update"; devices: readonly Device[] }
  | { kind: "mirror"; error: string };

/** Games the lists show. */
export const listed = (games: readonly GameSummary[]): GameSummary[] => games.filter((g) => !g.hidden);

/** Conflicts first (a choice is open), then older saves put back, devices where a game is stuck, a failing offsite mirror, then
 * agents to update. A hidden game asks only when saves are at stake, not where it is stuck. */
export function needs(
  games: readonly GameSummary[],
  devices: readonly Device[],
  mirror?: MirrorStatus,
): Need[] {
  const outdated = devices.filter((d) => d.outdated);
  return [
    ...games.filter((g) => g.conflict).map((game) => ({ kind: "conflict" as const, game })),
    ...games.filter((g) => g.overwritten).map((game) => ({ kind: "overwritten" as const, game })),
    ...listed(games)
      .filter((g) => g.stuck.length > 0)
      .map((game) => ({ kind: "stuck" as const, game })),
    ...(mirror?.enabled && mirror.lastError ? [{ kind: "mirror" as const, error: mirror.lastError }] : []),
    ...(outdated.length > 0 ? [{ kind: "update" as const, devices: outdated }] : []),
  ];
}

/** Games some device holds another state of than the current one. That settles itself, or is meant
 * to be so (back up only), but "everything in sync" would be wrong. */
export const notEverywhere = (games: readonly GameSummary[]): number =>
  listed(games).filter((g) => g.behind.length > 0).length;
