import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { TrashedVersion } from "@/bindings/TrashedVersion";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { ErrorNote } from "@/components/ui/error-note";
import { api } from "@/lib/api";
import { dateTime } from "@/lib/format";
import { m } from "@/paraglide/messages";
import { versionText } from "./version-label";

function Row({ version, onBack }: { version: TrashedVersion; onBack: () => void }) {
  const back = useMutation({
    mutationFn: () => api.patchVersion(version.meta.id, { pinned: true, label: null }),
    // Also after an error: it may be gone for good by now.
    onSettled: onBack,
  });
  return (
    <li className="flex flex-wrap items-center gap-x-3 gap-y-2 border-t py-3">
      <span className="flex min-w-60 flex-1 flex-col gap-0.5">
        <span className="text-sm font-medium">
          {dateTime(version.meta.createdAt)} · {version.deviceName}
        </span>
        <span className="text-xs text-muted-foreground">
          {versionText(version)} · {m.trash_gone({ when: dateTime(version.goneAt) })}
        </span>
      </span>
      <Button size="sm" variant="outline" disabled={back.isPending} onClick={() => back.mutate()}>
        {m.trash_back()}
      </Button>
      <ErrorNote error={back.error} className="w-full" />
    </li>
  );
}

/** The versions retention removed, folded; nothing when there are none. */
export function Trash({ game }: { game: string }) {
  const client = useQueryClient();
  const trash = useQuery({ queryKey: ["game", game, "trash"], queryFn: () => api.trash(game) });
  if (!trash.data?.length) return null;
  // The list of versions is under ["game", game] and is asked for again with it.
  const refresh = () => client.invalidateQueries({ queryKey: ["game", game] });
  return (
    <Card className="p-5">
      <details>
        <summary className="cursor-pointer rounded-md text-sm font-medium focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring">
          {m.trash_title({ n: trash.data.length })}
        </summary>
        <p className="py-3 text-[13px] text-muted-foreground">{m.trash_text()}</p>
        <ul>
          {trash.data.map((v) => (
            <Row key={v.meta.id} version={v} onBack={refresh} />
          ))}
        </ul>
      </details>
    </Card>
  );
}
