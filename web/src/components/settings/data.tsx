import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { ErrorNote } from "@/components/ui/error-note";
import { Input, Label } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { relative } from "@/lib/format";
import { useNow } from "@/lib/use-now";
import { m } from "@/paraglide/messages";

/** Imports an existing Ludusavi backup from an rclone remote or a folder. */
export function ImportCard() {
  const client = useQueryClient();
  const [source, setSource] = useState("");
  const imported = useMutation({
    mutationFn: () => api.importLudusavi(source),
    onSuccess: () => client.invalidateQueries({ queryKey: ["games"] }),
  });
  return (
    <Card>
      <CardHeader>
        <div className="flex flex-col gap-0.5">
          <CardTitle>{m.import_title()}</CardTitle>
          <CardDescription>{m.import_text()}</CardDescription>
        </div>
      </CardHeader>
      <CardContent>
        <form
          className="flex flex-wrap items-end gap-2"
          onSubmit={(e) => {
            e.preventDefault();
            imported.mutate();
          }}
        >
          <div className="flex min-w-72 flex-1 flex-col gap-1.5">
            <Label htmlFor="source">{m.import_source()}</Label>
            <Input
              id="source"
              value={source}
              onChange={(e) => setSource(e.target.value)}
              // i18n-ignore: an example rclone remote
              placeholder="gdrive:ludusavi-backup"
              required
            />
          </div>
          <Button type="submit" disabled={imported.isPending}>
            {imported.isPending ? m.import_running() : m.import_start()}
          </Button>
        </form>
        {imported.data && (
          <p className="mt-3 text-sm text-success">
            {m.import_done({
              games: imported.data.games,
              versions: imported.data.versions,
              skipped: imported.data.skipped,
            })}
          </p>
        )}
        {imported.data?.errors.map((e) => (
          <p key={e} className="mt-1 text-xs text-destructive">
            {e}
          </p>
        ))}
        <ErrorNote error={imported.error} className="mt-3 text-sm" />
      </CardContent>
    </Card>
  );
}

/** Where the offsite mirror stands. */
export function MirrorCard() {
  const overview = useQuery({ queryKey: ["overview"], queryFn: api.overview });
  const now = useNow();
  const mirror = overview.data?.mirror;
  return (
    <Card>
      <CardHeader>
        <div className="flex flex-col gap-0.5">
          <CardTitle>{m.mirror_title()}</CardTitle>
          <CardDescription>{m.mirror_text()}</CardDescription>
        </div>
      </CardHeader>
      <CardContent className="text-sm">
        {!mirror ? (
          <Skeleton className="h-16" />
        ) : !mirror.enabled ? (
          <p className="text-muted-foreground">{m.mirror_how()}</p>
        ) : (
          <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5">
            <dt className="text-muted-foreground">{m.mirror_target()}</dt>
            <dd className="font-mono text-[13px]">{mirror.remote}</dd>
            <dt className="text-muted-foreground">{m.mirror_last()}</dt>
            <dd>{mirror.lastOk ? relative(mirror.lastOk, now) : "–"}</dd>
            <dt className="text-muted-foreground">{m.mirror_waiting()}</dt>
            <dd>{mirror.pending}</dd>
            {mirror.lastError && (
              <>
                <dt className="text-muted-foreground">{m.mirror_error()}</dt>
                <dd className="text-destructive">{mirror.lastError}</dd>
              </>
            )}
          </dl>
        )}
      </CardContent>
    </Card>
  );
}
