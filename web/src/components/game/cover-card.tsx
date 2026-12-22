import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { CoverChoice } from "@/bindings/CoverChoice";
import type { CoverOrigin } from "@/bindings/CoverOrigin";
import type { GameDetail } from "@/bindings/GameDetail";
import { CoverPicker } from "@/components/game/cover-picker";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { Dialog, DialogContent, DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { ErrorNote } from "@/components/ui/error-note";
import { api } from "@/lib/api";
import { coverActions } from "@/lib/cover";
import { gameName } from "@/lib/game-name";
import { m } from "@/paraglide/messages";

const origins: Record<CoverOrigin, () => string> = {
  none: m.cover_from_none,
  steam: m.cover_from_steam,
  steamGridDb: m.cover_from_steamgriddb,
  chosen: m.cover_from_chosen,
  removed: m.cover_from_removed,
};

/** Where the game's cover comes from, and the way to choose another one or none. */
export function CoverCard({ game }: { game: GameDetail }) {
  const client = useQueryClient();
  const status = useQuery({ queryKey: ["steamgriddb"], queryFn: api.steamGridDb });
  const [open, setOpen] = useState(false);
  const refresh = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: ["game", game.id] }),
      client.invalidateQueries({ queryKey: ["games"] }),
    ]);
  const set = useMutation({
    mutationFn: (choice: CoverChoice) => api.setCover(game.id, choice),
    onSuccess: refresh,
  });
  const actions = coverActions(game.coverOrigin, game.cover !== null, status.data);

  return (
    <Card className="flex flex-wrap items-center gap-3 p-5">
      <div className="flex min-w-64 flex-1 flex-col gap-0.5">
        <h2 className="text-base font-semibold">{m.cover_title()}</h2>
        <p className="text-[13px] text-muted-foreground">
          {origins[game.coverOrigin]()} {!actions.choose && status.data && m.cover_need_key()}
        </p>
        <ErrorNote error={set.error} />
      </div>
      <div className="flex flex-wrap gap-1.5">
        {actions.choose && (
          <Button size="sm" variant="outline" onClick={() => setOpen(true)}>
            {m.cover_choose()}
          </Button>
        )}
        {actions.remove && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => set.mutate({ kind: "none" })}
            disabled={set.isPending}
          >
            {m.cover_remove()}
          </Button>
        )}
        {actions.automatic && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => set.mutate({ kind: "automatic" })}
            disabled={set.isPending}
          >
            {m.cover_automatic()}
          </Button>
        )}
      </div>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent className="max-w-2xl">
          <DialogTitle>{m.cover_choose()}</DialogTitle>
          <DialogDescription>{m.cover_choose_text()}</DialogDescription>
          {open && (
            <CoverPicker
              game={game.id}
              name={gameName(game)}
              onChosen={() => {
                setOpen(false);
                return refresh();
              }}
            />
          )}
        </DialogContent>
      </Dialog>
    </Card>
  );
}
