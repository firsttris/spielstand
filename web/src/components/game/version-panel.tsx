import { useMutation, useQueryClient } from "@tanstack/react-query";
import { DownloadIcon, ShieldCheckIcon } from "lucide-react";
import { useState } from "react";
import type { GameDetail } from "@/bindings/GameDetail";
import type { VersionRow } from "@/bindings/VersionRow";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { ErrorNote } from "@/components/ui/error-note";
import { Input, Label } from "@/components/ui/input";
import { Separator } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { dateTime } from "@/lib/format";
import { onDisk } from "@/lib/on-disk";
import { otherError, seenOf, stateChanged } from "@/lib/seen";
import { m } from "@/paraglide/messages";
import { LoadVersion, type Target } from "./load-version";
import { LoadedFiles } from "./loaded-files";
import { versionText } from "./version-label";

export function VersionPanel({
  game,
  row,
  target,
  onStateChanged,
}: {
  game: GameDetail;
  row: VersionRow;
  target: Target;
  onStateChanged: () => void;
}) {
  const client = useQueryClient();
  const { device } = target;
  const compareTo = onDisk(game, device);
  const [label, setLabel] = useState(row.label ?? "");

  const refresh = () => client.invalidateQueries({ queryKey: ["game", game.id] });
  const pin = useMutation({
    mutationFn: () => api.patchVersion(row.meta.id, { pinned: !row.pinned, label: null }),
    onSuccess: refresh,
  });
  const rename = useMutation({
    mutationFn: () => api.patchVersion(row.meta.id, { pinned: null, label }),
    onSuccess: refresh,
  });
  const resolve = useMutation({
    mutationFn: () => api.resolve(game.id, row.meta.id, seenOf(game)),
    onError: (e) => stateChanged(e) && onStateChanged(),
    onSettled: refresh,
  });

  return (
    // Next to the list it scrolls on its own when it is higher than the window. relative: the sr-only
    // texts are absolute and must stay inside the scrolled box.
    <Card className="relative flex flex-col gap-4 p-5 @min-[780px]:max-h-[calc(100dvh-3rem)] @min-[780px]:overflow-y-auto">
      <div className="flex flex-col gap-0.5">
        <span className="text-xs text-muted-foreground">{m.selected_version()}</span>
        <h2 id="selected-version" className="text-base font-semibold">
          {dateTime(row.meta.createdAt)} · {row.deviceName}
        </h2>
        <span className="text-[13px] text-muted-foreground">{versionText(row)}</span>
      </div>
      <Separator />

      <div className="flex flex-col gap-2">
        <span className="font-medium">
          {device ? m.what_happens_on({ device: device.name }) : m.what_happens()}
        </span>
        {device && compareTo === undefined ? (
          <p className="text-[13px] text-muted-foreground">{m.files_unknown({ device: device.name })}</p>
        ) : (
          <LoadedFiles onDisk={compareTo?.meta} version={row.meta} />
        )}
      </div>

      <p role="note" className="flex gap-2.5 rounded-lg border p-3 text-[13px] text-muted-foreground">
        <ShieldCheckIcon className="mt-0.5 size-4 shrink-0 text-success" />
        {m.restore_safety()}
      </p>
      {game.mode === "sync" && !row.isHead && (
        <p role="note" className="text-[13px] text-muted-foreground">
          {m.restore_continues()}
        </p>
      )}

      <LoadVersion game={game} row={row} target={target} onStateChanged={onStateChanged} />

      {game.openBranches.includes(row.meta.id) && (
        <Button variant="secondary" disabled={resolve.isPending} onClick={() => resolve.mutate()}>
          {m.resolve_this()}
        </Button>
      )}
      <ErrorNote error={otherError(resolve.error)} className="text-sm" />

      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          rename.mutate();
        }}
      >
        <div className="flex min-w-48 flex-1 flex-col gap-1.5">
          <Label htmlFor="label">{m.label_name()}</Label>
          <Input
            id="label"
            value={label}
            placeholder={m.label_placeholder()}
            onChange={(e) => setLabel(e.target.value)}
          />
        </div>
        <Button type="submit" variant="outline" disabled={rename.isPending}>
          {m.save()}
        </Button>
        <ErrorNote error={rename.error} className="w-full" />
      </form>
      <div className="flex flex-wrap gap-2">
        <Button variant="outline" onClick={() => pin.mutate()} disabled={pin.isPending}>
          {row.pinned ? m.unpin() : m.pin()}
        </Button>
        <Button variant="ghost" asChild>
          <a href={api.downloadUrl(row.meta.id)} download>
            <DownloadIcon /> {m.download()}
          </a>
        </Button>
        <ErrorNote error={pin.error} className="w-full" />
      </div>
    </Card>
  );
}
