import { useQueries } from "@tanstack/react-query";
import { Skeleton } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";
import { FileChanges } from "./file-changes";

/** What loading `version` does to a disk that holds `onDisk` (nothing, without one). Says nothing
 * about the files until both lists are there: half of them would look like files that go. */
export function LoadedFiles({ onDisk, version }: { onDisk?: string; version: string }) {
  const ids = onDisk === undefined || onDisk === version ? [version] : [version, onDisk];
  const lists = useQueries({
    queries: ids.map((id) => ({
      queryKey: ["version-files", id],
      queryFn: () => api.versionFiles(id),
      // A version never changes.
      staleTime: Number.POSITIVE_INFINITY,
    })),
  });
  const [next, other] = lists.map((list) => list.data);
  const current = onDisk === version ? next : onDisk === undefined ? [] : other;
  if (next && current) return <FileChanges current={current} next={next} />;
  // Asked again after an error it counts as pending, without data as before.
  return lists.some((list) => !list.data && list.errorUpdateCount > 0) ? (
    <p className="text-[13px] text-muted-foreground">{m.files_not_loaded()}</p>
  ) : (
    <Skeleton className="h-24" />
  );
}
