import { notifyManager, type Query, useQueryClient } from "@tanstack/react-query";
import { CloudOffIcon } from "lucide-react";
import { useCallback, useSyncExternalStore } from "react";
import { isUnauthorized } from "@/lib/errors";
import { m } from "@/paraglide/messages";

/** Its last answer is an error. While a query that never got data asks again its status is
 * "pending", which would let the note flicker. A page that shows the error itself says so with
 * `meta.ownError`; an ended session leads to the login. */
function failing({ state, meta }: Query): boolean {
  const failed = state.status === "error" || (state.data === undefined && state.errorUpdateCount > 0);
  return failed && !meta?.ownError && !isUnauthorized(state.error);
}

function useServerTrouble(): boolean {
  const cache = useQueryClient().getQueryCache();
  const subscribe = useCallback(
    (changed: () => void) => cache.subscribe(notifyManager.batchCalls(changed)),
    [cache],
  );
  return useSyncExternalStore(subscribe, () => cache.getAll().some((q) => q.isActive() && failing(q)));
}

/** Says for every page that what it shows may be old, instead of taking the page away. */
export function ServerTrouble() {
  const trouble = useServerTrouble();
  return (
    <div role="status" className="empty:hidden">
      {trouble && (
        <p className="flex items-start gap-3 rounded-lg border border-warning-border bg-warning-muted px-4 py-3 text-sm">
          <CloudOffIcon className="mt-0.5 size-4 shrink-0 text-warning" />
          {m.server_trouble()}
        </p>
      )}
    </div>
  );
}
