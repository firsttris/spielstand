import type { Alert } from "@/bindings/Alert";
import type { GameDetail } from "@/bindings/GameDetail";
import type { VersionRow } from "@/bindings/VersionRow";

export type BringBack = {
  version: string;
  /** The current state grew from the lost one: played on since, it is the one to load. */
  playedOn: boolean;
  /** The current state that stops being it although the lost one does not build on it. */
  replaces: VersionRow | undefined;
  endsConflict: boolean;
};

/** What brings a PC its newer state back. Decided by descent, never by time: the current state if it
 * builds on the lost one, else the lost one, which every PC then goes on from. The server says what
 * builds on what: it also knows the versions that are not on the page any more. */
export function bringBack(
  { head, versions, conflict }: Pick<GameDetail, "head" | "versions" | "conflict">,
  {
    lostVersion: lost,
    headBuildsOnLost,
    lostBuildsOnHead,
  }: Pick<Alert, "lostVersion" | "headBuildsOnLost" | "lostBuildsOnHead">,
): BringBack {
  if (head !== null && headBuildsOnLost) {
    return { version: head, playedOn: head !== lost, replaces: undefined, endsConflict: false };
  }
  return {
    version: lost,
    playedOn: false,
    replaces: lostBuildsOnHead ? undefined : versions.find((v) => v.meta.id === head),
    endsConflict: conflict,
  };
}
