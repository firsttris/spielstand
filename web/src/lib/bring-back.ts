import type { GameDetail } from "@/bindings/GameDetail";
import type { VersionRow } from "@/bindings/VersionRow";

/** `id` and every version it grew from, by both parents, as far as the page knows them. */
function lineage(versions: readonly VersionRow[], id: string): ReadonlySet<string> {
  const parents = new Map(versions.map(({ meta }) => [meta.id, [meta.parent, meta.mergedFrom]]));
  const found = new Set([id]);
  // A set hands out what is added to it on the way, too.
  for (const known of found) {
    for (const parent of parents.get(known) ?? []) if (parent) found.add(parent);
  }
  return found;
}

export type BringBack = {
  version: string;
  /** The current state grew from the lost one: played on since, it is the one to load. */
  playedOn: boolean;
  /** The current state that stops being it although the lost one does not build on it. */
  replaces: VersionRow | undefined;
  endsConflict: boolean;
};

/** What brings a PC its newer state back. Decided by descent, never by time: the current state if it
 * builds on the lost one, else the lost one, which every PC then goes on from. */
export function bringBack(
  { head, versions, conflict }: Pick<GameDetail, "head" | "versions" | "conflict">,
  lost: string,
): BringBack {
  if (head !== null && lineage(versions, head).has(lost)) {
    return { version: head, playedOn: head !== lost, replaces: undefined, endsConflict: false };
  }
  const forward = head === null || lineage(versions, lost).has(head);
  return {
    version: lost,
    playedOn: false,
    replaces: forward ? undefined : versions.find((v) => v.meta.id === head),
    endsConflict: conflict,
  };
}
