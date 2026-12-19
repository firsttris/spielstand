import { CheckIcon, CopyIcon, XIcon } from "lucide-react";
import { middleEllipsis } from "@/lib/path";
import { copyLabel, useCopy } from "@/lib/use-copy";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";

/** A path shortened in the middle, the whole of it in the tooltip and for screen readers, with a
 * button that copies it. */
export function PathText({ path, max = 56, className }: { path: string; max?: number; className?: string }) {
  const { state, copy } = useCopy();
  const short = middleEllipsis(path, max);
  const label = state === "idle" ? m.path_copy() : copyLabel(state);
  return (
    <span className={cn("inline-flex min-w-0 items-center gap-1 font-mono text-xs", className)}>
      {/* relative: the sr-only text is absolute and must stay inside the clipped box (no page overflow) */}
      <code className="relative min-w-0 truncate" title={path}>
        {short === path ? (
          path
        ) : (
          <>
            <span aria-hidden="true">{short}</span>
            <span className="sr-only">{path}</span>
          </>
        )}
      </code>
      <button
        type="button"
        onClick={() => copy(path)}
        aria-label={label}
        title={label}
        className="inline-flex size-6 shrink-0 items-center justify-center rounded-sm text-muted-foreground hover:bg-accent hover:text-foreground focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
      >
        {state === "copied" ? (
          <CheckIcon className="size-3.5 text-success" />
        ) : state === "failed" ? (
          <XIcon className="size-3.5 text-destructive" />
        ) : (
          <CopyIcon className="size-3.5" />
        )}
      </button>
      <span role="status" className="sr-only">
        {state === "idle" ? "" : label}
      </span>
    </span>
  );
}
