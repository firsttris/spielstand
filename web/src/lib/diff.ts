import type { FileEntry } from "@/bindings/FileEntry";

export type Change = "same" | "replaced" | "added" | "removed";

/** `size` is the file's size in the version loaded, or on the disk for a file that goes. */
export type FileChange = { path: string; change: Change; size: number };

/** What loading `next` does to a disk that holds `current`. */
export function diffFiles(current: FileEntry[], next: FileEntry[]): FileChange[] {
  const now = new Map(current.map((f) => [f.path, f]));
  const then = new Map(next.map((f) => [f.path, f]));
  const changes: FileChange[] = [];
  for (const [path, file] of then) {
    const had = now.get(path)?.sha256;
    const change = had === undefined ? "added" : had === file.sha256 ? "same" : "replaced";
    changes.push({ path, change, size: file.size });
  }
  for (const [path, file] of now) {
    if (!then.has(path)) changes.push({ path, change: "removed", size: file.size });
  }
  const order: Record<Change, number> = { replaced: 0, added: 1, removed: 2, same: 3 };
  return changes.sort((a, b) => order[a.change] - order[b.change] || a.path.localeCompare(b.path));
}

/** `<root:steam>/steamapps/…/Game/Save/x.sav` → `Save/x.sav`: the part a person recognises. */
export function shortPath(path: string): string {
  const parts = path.split("/");
  return parts.length <= 2 ? path : parts.slice(-2).join("/");
}
