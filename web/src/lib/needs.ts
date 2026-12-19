import type { Device } from "@/bindings/Device";
import type { GameSummary } from "@/bindings/GameSummary";
import type { MirrorStatus } from "@/bindings/MirrorStatus";

/** Something on the overview only the person can settle. */
export type Need =
  | { kind: "conflict"; game: GameSummary }
  | { kind: "overwritten"; game: GameSummary }
  | { kind: "update"; device: Device }
  | { kind: "mirror"; error: string };

/** Conflicts first (a choice is open), then older saves put back, a failing offsite mirror, then
 * agents to update. */
export function needs(
  games: readonly GameSummary[],
  devices: readonly Device[],
  mirror?: MirrorStatus,
): Need[] {
  return [
    ...games.filter((g) => g.conflict).map((game) => ({ kind: "conflict" as const, game })),
    ...games.filter((g) => g.overwritten).map((game) => ({ kind: "overwritten" as const, game })),
    ...(mirror?.enabled && mirror.lastError ? [{ kind: "mirror" as const, error: mirror.lastError }] : []),
    ...devices.filter((d) => d.outdated).map((device) => ({ kind: "update" as const, device })),
  ];
}
