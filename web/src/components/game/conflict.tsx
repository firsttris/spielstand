import { useMutation, useQueryClient } from "@tanstack/react-query";
import { GitForkIcon, TriangleAlertIcon } from "lucide-react";
import type { ConflictSide } from "@/bindings/ConflictSide";
import type { ConflictView } from "@/bindings/ConflictView";
import type { GameDetail } from "@/bindings/GameDetail";
import type { VersionRow } from "@/bindings/VersionRow";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { api } from "@/lib/api";
import { changedFiles } from "@/lib/conflict";
import { dateTime, duration } from "@/lib/format";
import { seenOf, stateChanged } from "@/lib/seen";
import { m } from "@/paraglide/messages";
import { ConflictFiles } from "./conflict-files";
import { triggerText } from "./version-label";

function played(side: ConflictSide): string {
  if (side.playedSeconds === null || side.versionsSince === null) return m.conflict_unknown();
  return m.conflict_played_value({ time: duration(side.playedSeconds), n: side.versionsSince });
}

function Ancestor({ view }: { view: ConflictView }) {
  return (
    <p className="flex gap-2.5 rounded-lg border p-3 text-[13px] text-muted-foreground">
      <GitForkIcon className="mt-0.5 size-4 shrink-0" />
      {view.ancestor
        ? m.conflict_ancestor({ when: dateTime(view.ancestor.createdAt), device: view.ancestor.deviceName })
        : m.conflict_no_ancestor()}
    </p>
  );
}

/** Played on two PCs: the head and each open branch side by side, compared from their common
 *  ancestor, one click to choose. */
export function ConflictChooser({ game, onStateChanged }: { game: GameDetail; onStateChanged: () => void }) {
  const client = useQueryClient();
  const view = game.conflictView;
  const rows = new Map(game.versions.map((v) => [v.meta.id, v]));
  const sides = (view?.sides ?? [])
    .map((s) => ({ side: s, row: rows.get(s.version) }))
    .filter((s): s is { side: ConflictSide; row: VersionRow } => s.row !== undefined);
  const resolve = useMutation({
    mutationFn: (version: string) => api.resolve(game.id, version, seenOf(game)),
    // Refused because the game moved on: the reload shows what changed, the page says why.
    onError: (e) => stateChanged(e) && onStateChanged(),
    onSettled: () => client.invalidateQueries({ queryKey: ["game", game.id] }),
  });

  return (
    <Card
      className="flex flex-col gap-4 border-amber-500/40 p-5"
      role="region"
      aria-labelledby="conflict-title"
    >
      <div className="flex gap-3">
        <TriangleAlertIcon className="mt-0.5 size-5 shrink-0 text-warning" />
        <div className="flex flex-col gap-0.5">
          <h2 id="conflict-title" className="font-semibold">
            {m.conflict_title()}
          </h2>
          <p className="text-sm text-muted-foreground">{m.conflict_text()}</p>
        </div>
      </div>
      {view && <Ancestor view={view} />}
      <div className="grid grid-cols-[repeat(auto-fit,minmax(240px,1fr))] gap-3">
        {sides.map(({ side, row }, i) => (
          <section
            key={row.meta.id}
            aria-label={row.deviceName}
            className="flex flex-col gap-3 rounded-lg border p-4"
          >
            <span className="flex items-center gap-2 font-semibold">
              {row.deviceName}
              {row.isHead && (
                <Badge variant="success" className="h-5 px-1.5 text-[11px]">
                  {m.conflict_current()}
                </Badge>
              )}
            </span>
            <dl className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-[13px]">
              <dt className="text-muted-foreground">{m.conflict_when()}</dt>
              <dd>{dateTime(row.meta.createdAt)}</dd>
              <dt className="text-muted-foreground">{m.conflict_why()}</dt>
              <dd>{triggerText(row)}</dd>
              <dt className="text-muted-foreground">{m.conflict_played()}</dt>
              <dd>{played(side)}</dd>
              <dt className="text-muted-foreground">
                {view?.ancestor ? m.conflict_changed() : m.conflict_differing()}
              </dt>
              <dd>{view ? changedFiles(view, i) : "–"}</dd>
            </dl>
            <Button
              size="sm"
              className="mt-auto"
              disabled={resolve.isPending}
              onClick={() => resolve.mutate(row.meta.id)}
            >
              {m.conflict_choose()}
            </Button>
          </section>
        ))}
      </div>
      {view && <ConflictFiles view={view} sides={sides.map((s) => s.row)} />}
      {resolve.error && !stateChanged(resolve.error) && (
        <p role="alert" className="text-sm text-destructive">
          {resolve.error.message}
        </p>
      )}
    </Card>
  );
}
