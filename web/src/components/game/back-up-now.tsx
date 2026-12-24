import { useMutation } from "@tanstack/react-query";
import { SaveIcon } from "lucide-react";
import type { GameLocation } from "@/bindings/GameLocation";
import { Button } from "@/components/ui/button";
import { ErrorNote } from "@/components/ui/error-note";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";

/** Backs the saves up on one PC right now, e.g. before something risky; for a PC that is there and
 * has saves of the game. */
export function BackUpNow({ game, location }: { game: string; location: GameLocation }) {
  const backUp = useMutation({ mutationFn: () => api.backUp(game, location.deviceId) });
  if (!location.online || !location.report?.location) return null;
  return (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 pl-6 text-[13px]">
      <Button size="sm" variant="outline" disabled={backUp.isPending} onClick={() => backUp.mutate()}>
        <SaveIcon /> {m.back_up_now()}
      </Button>
      {backUp.isSuccess && (
        <p role="status" className="text-muted-foreground">
          {m.back_up_sent()}
        </p>
      )}
      <ErrorNote error={backUp.error} />
    </div>
  );
}
