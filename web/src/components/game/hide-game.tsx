import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { GameDetail } from "@/bindings/GameDetail";
import { Button } from "@/components/ui/button";
import { ErrorNote } from "@/components/ui/error-note";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";

/** Leaves the game out of the lists, or takes it back in. Its saves are looked after either way. */
export function HideGame({ game }: { game: GameDetail }) {
  const client = useQueryClient();
  const change = useMutation({
    mutationFn: () => api.setHidden(game.id, !game.hidden),
    onSuccess: () => client.invalidateQueries(),
  });
  return (
    <section className="flex flex-wrap items-center gap-3">
      <div className="flex min-w-64 flex-1 flex-col gap-0.5">
        <h3 className="text-sm font-semibold">{m.hide_title()}</h3>
        <p className="text-[13px] text-muted-foreground">{game.hidden ? m.hide_is() : m.hide_text()}</p>
      </div>
      <Button size="sm" variant="outline" disabled={change.isPending} onClick={() => change.mutate()}>
        {game.hidden ? m.hide_undo() : m.hide_do()}
      </Button>
      <ErrorNote error={change.error} className="w-full" />
    </section>
  );
}
