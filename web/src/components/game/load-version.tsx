import { useMutation, useQueryClient } from "@tanstack/react-query";
import type { Device } from "@/bindings/Device";
import type { GameDetail } from "@/bindings/GameDetail";
import type { VersionRow } from "@/bindings/VersionRow";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { api } from "@/lib/api";
import { seenOf, stateChanged } from "@/lib/seen";
import { m } from "@/paraglide/messages";

/** The PCs, and the one a version is loaded on. */
export type Target = {
  devices: Device[];
  device: Device | undefined;
  choose: (id: string) => void;
};

/** Why nothing can be loaded on the PC right now. */
function blocked(device: Device, game: string): string | undefined {
  if (!device.online) return m.restore_offline({ device: device.name });
  return device.playing === game ? m.restore_running({ device: device.name }) : undefined;
}

/** Chooses the PC and loads the version on it. */
export function LoadVersion({
  game,
  row,
  target: { devices, device, choose },
  onStateChanged,
}: {
  game: GameDetail;
  row: VersionRow;
  target: Target;
  onStateChanged: () => void;
}) {
  const client = useQueryClient();
  const restore = useMutation({
    mutationFn: (to: Device) => api.restore(game.id, to.id, row.meta.id, seenOf(game)),
    onError: (e) => stateChanged(e) && onStateChanged(),
    onSettled: () => client.invalidateQueries({ queryKey: ["game", game.id] }),
  });
  const offered = devices.filter((d) => d.online || d.id === device?.id);
  const reason = device && blocked(device, game.id);

  return (
    <>
      {offered.length === 0 ? (
        <p className="text-sm text-muted-foreground">{m.restore_no_device()}</p>
      ) : (
        <div className="flex flex-wrap gap-2">
          <Select value={device?.id ?? ""} onValueChange={choose}>
            <SelectTrigger className="min-w-36" aria-label={m.target_device()}>
              <SelectValue placeholder={m.restore_choose_device()} />
            </SelectTrigger>
            <SelectContent>
              {offered.map((d) => (
                <SelectItem key={d.id} value={d.id}>
                  {d.online ? m.restore_on({ device: d.name }) : m.restore_on_offline({ device: d.name })}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <Button
            className="flex-[1_1_140px]"
            disabled={!device || !!reason || restore.isPending}
            aria-describedby={reason ? "load-blocked" : undefined}
            onClick={() => device && restore.mutate(device)}
          >
            {m.restore_button()}
          </Button>
        </div>
      )}
      {reason && (
        <p id="load-blocked" role="status" className="text-[13px] text-muted-foreground">
          {reason}
        </p>
      )}
      {restore.isSuccess && (
        <p className="text-sm text-success">{m.restore_sent({ device: restore.variables.name })}</p>
      )}
      {restore.error && !stateChanged(restore.error) && (
        <p role="alert" className="text-sm text-destructive">
          {restore.error.message}
        </p>
      )}
    </>
  );
}
