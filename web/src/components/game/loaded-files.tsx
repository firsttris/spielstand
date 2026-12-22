import { useQueries } from "@tanstack/react-query";
import { useState } from "react";
import type { VersionMeta } from "@/bindings/VersionMeta";
import { Skeleton } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";
import { FileChanges } from "./file-changes";

/** What loading `version` does to a disk that holds `onDisk` (nothing, without one). Says nothing
 * about the files until both lists are there: half of them would look like files that go. */
export function LoadedFiles({ onDisk, version }: { onDisk?: VersionMeta; version: VersionMeta }) {
  // Kept here: the lists go away while those of a newly uploaded state load.
  const [sameOpen, setSameOpen] = useState(false);
  const compared = !onDisk || onDisk.id === version.id ? [version] : [version, onDisk];
  const lists = useQueries({
    queries: compared.map(({ id, contentHash }) => ({
      // Its saves never change, but the server may rewrite their paths when it starts
      // (server/src/home_paths.rs); the version then has another content hash.
      queryKey: ["version-files", id, contentHash],
      queryFn: () => api.versionFiles(id),
      staleTime: Number.POSITIVE_INFINITY,
    })),
  });
  const [next, other] = lists.map((list) => list.data);
  const current = !onDisk ? [] : onDisk.id === version.id ? next : other;
  if (next && current)
    return <FileChanges current={current} next={next} sameOpen={sameOpen} onSameOpen={setSameOpen} />;
  // Asked again after an error it counts as pending, without data as before.
  return lists.some((list) => !list.data && list.errorUpdateCount > 0) ? (
    <p className="text-[13px] text-muted-foreground">{m.files_not_loaded()}</p>
  ) : (
    <Skeleton className="h-24" />
  );
}
