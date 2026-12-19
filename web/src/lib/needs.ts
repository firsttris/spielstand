import type { Device } from "@/bindings/Device";
import type { GameSummary } from "@/bindings/GameSummary";

/** Something on the overview only the person can settle. */
export type Need =
  | { kind: "conflict"; game: GameSummary }
  | { kind: "overwritten"; game: GameSummary }
  | { kind: "update"; device: Device };

/** Conflicts first (a choice is open), then older saves put back, then agents to update. */
export function needs(games: readonly GameSummary[], devices: readonly Device[]): Need[] {
  return [
    ...games.filter((g) => g.conflict).map((game) => ({ kind: "conflict" as const, game })),
    ...games.filter((g) => g.overwritten).map((game) => ({ kind: "overwritten" as const, game })),
    ...devices.filter((d) => d.outdated).map((device) => ({ kind: "update" as const, device })),
  ];
}
