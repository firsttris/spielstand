import { useMutation, useQueryClient } from "@tanstack/react-query";
import { HistoryIcon } from "lucide-react";
import type { Alert } from "@/bindings/Alert";
import type { Device } from "@/bindings/Device";
import type { SeenState } from "@/bindings/SeenState";
import { Button } from "@/components/ui/button";
import { ErrorNote } from "@/components/ui/error-note";
import { api } from "@/lib/api";
import { dateTime } from "@/lib/format";
import { otherError, stateChanged } from "@/lib/seen";
import { m } from "@/paraglide/messages";

/** A newer save another program replaced with an older one, and the way back. */
type Props = { devices: Device[]; seen: SeenState; onStateChanged: () => void };

function AlertRow({ alert, devices, seen, onStateChanged }: Props & { alert: Alert }) {
  const client = useQueryClient();
  const refresh = () => client.invalidateQueries({ queryKey: ["game", alert.game] });
  const restore = useMutation({
    mutationFn: () => api.restore(alert.game, alert.deviceId, alert.lostVersion, seen),
    onError: (e) => stateChanged(e) && onStateChanged(),
    onSettled: refresh,
  });
  // The agent loads nothing into a running game, but the server would already move the state.
  const running = devices.some((d) => d.id === alert.deviceId && d.playing === alert.game);
  const reasonId = `alert-${alert.id}-blocked`;
  const dismiss = useMutation({ mutationFn: () => api.dismissAlert(alert.id), onSuccess: refresh });
  return (
    <section
      role="alert"
      aria-label={m.alert_title()}
      className="flex flex-col gap-3 rounded-lg border border-warning-border bg-warning-muted px-4 py-3.5"
    >
      <div className="flex gap-3">
        <HistoryIcon className="mt-0.5 size-4 shrink-0 text-warning" />
        <div className="flex flex-col gap-0.5">
          <h2 className="text-sm font-medium text-warning">{m.alert_title()}</h2>
          <p className="text-sm text-muted-foreground">
            {m.alert_text({
              device: alert.deviceName,
              when: alert.lostAt ? dateTime(alert.lostAt) : "–",
            })}
          </p>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 pl-7">
        <Button
          size="sm"
          disabled={running || restore.isPending || restore.isSuccess}
          aria-describedby={running ? reasonId : undefined}
          onClick={() => restore.mutate()}
        >
          {m.alert_restore({ device: alert.deviceName })}
        </Button>
        <Button size="sm" variant="ghost" disabled={dismiss.isPending} onClick={() => dismiss.mutate()}>
          {m.alert_dismiss()}
        </Button>
        {running && (
          <span id={reasonId} className="text-[13px] text-muted-foreground">
            {m.restore_running({ device: alert.deviceName })}
          </span>
        )}
        {restore.isSuccess && (
          <span className="text-[13px] text-success">{m.alert_sent({ device: alert.deviceName })}</span>
        )}
        <ErrorNote error={otherError(restore.error)} />
        <ErrorNote error={dismiss.error} />
      </div>
    </section>
  );
}

/** `seen`: the game's state the page shows, which loading the lost state starts from. */
export function OverwriteAlerts({ alerts, ...props }: Props & { alerts: Alert[] }) {
  return (
    <>
      {alerts.map((a) => (
        <AlertRow key={a.id} alert={a} {...props} />
      ))}
    </>
  );
}
