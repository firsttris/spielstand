import type { CoverGameHit } from "@/bindings/CoverGameHit";
import type { CoverOrigin } from "@/bindings/CoverOrigin";
import type { SteamGridDbStatus } from "@/bindings/SteamGridDbStatus";

/** What can be done with a game's cover on its page. */
export type CoverActions = { choose: boolean; remove: boolean; automatic: boolean };

/** The picker needs covers switched on and a SteamGridDB key on the server. */
export function canChoose(status: SteamGridDbStatus | undefined): boolean {
  return !!status && status.enabled && status.key !== "none";
}

export function coverActions(
  origin: CoverOrigin,
  hasCover: boolean,
  status: SteamGridDbStatus | undefined,
): CoverActions {
  return {
    choose: canChoose(status),
    remove: hasCover,
    // A choice by hand (or a removed cover) is kept until the person hands the game back.
    automatic: origin === "chosen" || origin === "removed",
  };
}

/** A search result as the picker lists it: two games of one name differ by their year. */
export function hitLabel(hit: CoverGameHit): string {
  return hit.year === null ? hit.name : `${hit.name} (${hit.year})`;
}
