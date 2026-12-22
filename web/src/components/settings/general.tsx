import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { SaveMode } from "@/bindings/SaveMode";
import { modeText } from "@/components/mode-label";
import { Card, CardDescription, CardTitle } from "@/components/ui/card";
import { ErrorNote } from "@/components/ui/error-note";
import { Skeleton } from "@/components/ui/misc";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";

/** The mode for every game without its own. */
export function DefaultModeCard() {
  const client = useQueryClient();
  const settings = useQuery({ queryKey: ["settings"], queryFn: api.settings });
  const defaultMode = useMutation({
    mutationFn: (mode: SaveMode) => api.setDefaultMode(mode),
    onSuccess: (saved) => client.setQueryData(["settings"], saved),
  });
  return (
    <Card className="flex flex-wrap items-center gap-3 p-5">
      <div className="flex min-w-72 flex-1 flex-col gap-0.5">
        <CardTitle>{m.default_mode_title()}</CardTitle>
        <CardDescription>
          {m.default_mode_text()} {settings.data && modeText(settings.data.defaultMode)}
        </CardDescription>
      </div>
      {!settings.data ? (
        <Skeleton className="h-10 w-48" />
      ) : (
        <Select
          value={settings.data.defaultMode}
          onValueChange={(v) => defaultMode.mutate(v as SaveMode)}
          disabled={defaultMode.isPending}
        >
          <SelectTrigger className="w-48" aria-label={m.default_mode_title()}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="sync">{m.mode_sync()}</SelectItem>
            <SelectItem value="backup">{m.mode_backup()}</SelectItem>
          </SelectContent>
        </Select>
      )}
      <ErrorNote error={defaultMode.error} className="w-full" />
    </Card>
  );
}
