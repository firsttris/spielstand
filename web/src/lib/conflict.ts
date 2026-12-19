import type { ConflictView } from "@/bindings/ConflictView";
import type { SideFile } from "@/bindings/SideFile";

/** How one side's copy of a file reads in the chooser; without an ancestor only whether it is there. */
export type Cell = "changed" | "added" | "removed" | "unchanged" | "absent" | "present" | "missing";

export function cell(file: SideFile): Cell {
  if (file.change !== null) return file.change;
  return file.size === null ? "missing" : "present";
}

/** Files this side changed, added or removed since the ancestor; without one, the files that differ. */
export function changedFiles(view: ConflictView, side: number): number {
  return view.files.filter((f) => {
    const mine = f.sides[side];
    if (!mine) return false;
    if (mine.change === null) return !f.sidesAgree;
    return mine.change !== "unchanged" && mine.change !== "absent";
  }).length;
}
