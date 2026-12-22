import type { FileEntry } from "@/bindings/FileEntry";
import { Badge } from "@/components/ui/badge";
import { PathText } from "@/components/ui/path-text";
import { type Change, diffFiles, type FileChange } from "@/lib/diff";
import { bytes } from "@/lib/format";
import { m } from "@/paraglide/messages";

const changeBadge: Record<
  Change,
  { variant: "default" | "info" | "warning" | "success"; text: () => string }
> = {
  same: { variant: "default", text: m.change_same },
  replaced: { variant: "info", text: m.change_replaced },
  added: { variant: "success", text: m.change_added },
  removed: { variant: "warning", text: m.change_removed },
};

/** Scrolls on its own when long, so what follows the list stays in reach. */
function FileList({ changes }: { changes: FileChange[] }) {
  return (
    // relative: the rows' sr-only texts are absolute and must stay inside the scrolled box
    <ul className="relative max-h-72 overflow-y-auto rounded-lg border">
      {changes.map((c) => (
        <li
          key={c.path}
          className="flex items-center gap-2.5 border-b border-border/50 px-3 py-1.5 last:border-0"
        >
          <Badge
            variant={changeBadge[c.change].variant}
            className="h-5 w-[72px] justify-center px-0 text-[11px]"
          >
            {changeBadge[c.change].text()}
          </Badge>
          <PathText path={c.path} max={40} className="min-w-0 flex-1" />
          <span className="shrink-0 font-mono text-xs text-muted-foreground">{bytes(c.size)}</span>
        </li>
      ))}
    </ul>
  );
}

/** What loading `next` does to a disk that holds `current`; files that stay the same are folded. */
export function FileChanges({
  current,
  next,
  sameOpen,
  onSameOpen,
}: {
  current: FileEntry[];
  next: FileEntry[];
  sameOpen: boolean;
  onSameOpen: (open: boolean) => void;
}) {
  const changes = diffFiles(current, next);
  const changed = changes.filter((c) => c.change !== "same");
  const same = changes.filter((c) => c.change === "same");
  return (
    <>
      {changed.length > 0 && <FileList changes={changed} />}
      {same.length > 0 && (
        <details className="text-[13px]" open={sameOpen} onToggle={(e) => onSameOpen(e.currentTarget.open)}>
          <summary className="w-fit cursor-pointer rounded-sm text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50">
            {m.files_same({ n: same.length })}
          </summary>
          <div className="pt-2">
            <FileList changes={same} />
          </div>
        </details>
      )}
    </>
  );
}
