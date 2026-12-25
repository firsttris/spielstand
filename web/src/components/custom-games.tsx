import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { CustomGame } from "@/bindings/CustomGame";
import type { CustomGameRow } from "@/bindings/CustomGameRow";
import { CustomGameEditor } from "@/components/custom-game-editor";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { ConfirmButton } from "@/components/ui/confirm-button";
import { ErrorNote } from "@/components/ui/error-note";
import { Skeleton } from "@/components/ui/misc";
import { PathText } from "@/components/ui/path-text";
import { api } from "@/lib/api";
import { otherError, stateChanged } from "@/lib/seen";
import { m } from "@/paraglide/messages";

/** One custom game: where it is in effect, its paths, and what can be done with it. */
function CustomGameItem({
  row,
  onEdit,
  onRemoved,
}: {
  row: CustomGameRow;
  onEdit: () => void;
  onRemoved: () => void;
}) {
  const client = useQueryClient();
  const refresh = () => client.invalidateQueries({ queryKey: ["customGames"] });
  const takeOver = useMutation({
    mutationFn: () => api.takeOverCustomGame(row),
    onSettled: refresh,
  });
  const remove = useMutation({
    mutationFn: () => api.removeCustomGame(row.game.name),
    onSuccess: () => {
      onRemoved();
      return refresh();
    },
  });
  const error = otherError(takeOver.error) ?? remove.error;
  return (
    <li
      className="flex flex-col gap-2 border-t border-border/50 py-3 first:border-0"
      aria-label={row.game.name}
    >
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-medium">{row.game.name}</span>
        {row.proposedBy ? (
          <Badge variant="warning">{m.custom_proposed({ device: row.proposedByName ?? "?" })}</Badge>
        ) : (
          <Badge variant="success">{m.custom_everywhere()}</Badge>
        )}
        {row.game.extend && <Badge variant="outline">{m.custom_extends()}</Badge>}
        <span className="ml-auto flex flex-wrap gap-1.5">
          {row.proposedBy && (
            <Button size="sm" onClick={() => takeOver.mutate()} disabled={takeOver.isPending}>
              {m.custom_take_over()}
            </Button>
          )}
          <Button size="sm" variant="outline" onClick={onEdit}>
            {m.custom_edit()}
          </Button>
          <ConfirmButton
            variant="ghost"
            question={m.custom_remove_confirm({ game: row.game.name })}
            confirm={m.custom_remove()}
            disabled={remove.isPending}
            onConfirm={() => remove.mutate()}
          >
            {m.custom_remove()}
          </ConfirmButton>
        </span>
      </div>
      <ul className="flex flex-col text-muted-foreground">
        {row.game.files.map((f) => (
          <li key={f} className="flex min-w-0">
            <PathText path={f} />
          </li>
        ))}
      </ul>
      {row.proposedBy && stateChanged(takeOver.error) && (
        <p role="alert" className="text-sm text-info">
          {m.custom_changed()}
        </p>
      )}
      <ErrorNote error={error} />
    </li>
  );
}

/** Games Spielstand does not find on its own, and devices' proposals waiting to be taken over. */
export function CustomGames() {
  const games = useQuery({ queryKey: ["customGames"], queryFn: api.customGames });
  // `opened` counts, so that a click on Edit starts from what is stored, also for the same game.
  const [editor, setEditor] = useState<{ opened: number; game?: CustomGame }>({ opened: 0 });
  const edit = (game: CustomGame) => setEditor(({ opened }) => ({ opened: opened + 1, game }));
  // A slow save ends only the editing it belongs to, not the one opened since.
  const done = () => setEditor((now) => (now.opened === editor.opened ? { opened: now.opened + 1 } : now));
  return (
    <Card>
      <CardHeader>
        <div className="flex flex-col gap-0.5">
          <CardTitle>{m.custom_title()}</CardTitle>
          <CardDescription>{m.custom_text()}</CardDescription>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-4">
        {!games.data && <Skeleton className="h-16" />}
        {games.data?.length === 0 && <p className="text-sm text-muted-foreground">{m.custom_empty()}</p>}
        {games.data && games.data.length > 0 && (
          <ul aria-label={m.custom_title()}>
            {games.data.map((row) => (
              <CustomGameItem
                key={row.game.name}
                row={row}
                onEdit={() => edit(row.game)}
                onRemoved={() => editor.game?.name === row.game.name && done()}
              />
            ))}
          </ul>
        )}
        <CustomGameEditor key={editor.opened} editing={editor.game} onDone={done} />
      </CardContent>
    </Card>
  );
}
