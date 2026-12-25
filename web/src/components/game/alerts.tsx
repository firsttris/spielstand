import { useMutation, useQueryClient } from "@tanstack/react-query";
import { HistoryIcon } from "lucide-react";
import type { Alert } from "@/bindings/Alert";
import type { Device } from "@/bindings/Device";
import type { GameDetail } from "@/bindings/GameDetail";
import { Button } from "@/components/ui/button";
import { ConfirmButton } from "@/components/ui/confirm-button";
import { ErrorNote } from "@/components/ui/error-note";
import { api } from "@/lib/api";
import { type BringBack, bringBack } from "@/lib/bring-back";
import { dateTime } from "@/lib/format";
import { otherError, seenOf, stateChanged } from "@/lib/seen";
import { m } from "@/paraglide/messages";

type Props = { game: GameDetail; devices: Device[]; onStateChanged: () => void };

/** What bringing the state back ends for the other PCs, to be confirmed; nothing if it ends nothing. */
function question({ replaces, endsConflict }: BringBack): string {
  return [
    replaces && m.alert_replaces({ when: dateTime(replaces.meta.createdAt), device: replaces.deviceName }),
    endsConflict && m.alert_ends_conflict(),
  ]
    .filter(Boolean)
    .join(" ");
}

/** The way back to the newer state, with what it means for the other PCs. */
function Restore({ alert, game, devices, onStateChanged }: Props & { alert: Alert }) {
  const client = useQueryClient();
  const back = bringBack(game, alert.lostVersion);
  const restore = useMutation({
    mutationFn: () => api.restore(game.id, alert.deviceId, back.version, seenOf(game)),
    onError: (e) => stateChanged(e) && onStateChanged(),
    onSettled: () => client.invalidateQueries({ queryKey: ["game", game.id] }),
  });
  const device = alert.deviceName;
  // The agent loads nothing into a running game, but the server would already move the state.
  const running = devices.some((d) => d.id === alert.deviceId && d.playing === game.id);
  const reasonId = `alert-${alert.id}-blocked`;
  const asks = question(back);
  const label = back.playedOn ? m.alert_restore_head({ device }) : m.alert_restore({ device });
  const button = {
    disabled: running || restore.isPending,
    "aria-describedby": running ? reasonId : undefined,
    children: label,
  };
  return (
    <>
      {asks ? (
        <ConfirmButton question={asks} confirm={label} onConfirm={() => restore.mutate()} {...button} />
      ) : (
        <Button size="sm" onClick={() => restore.mutate()} {...button} />
      )}
      {running && (
        <span id={reasonId} className="text-[13px] text-muted-foreground">
          {m.restore_running({ device })}
        </span>
      )}
      {restore.isSuccess && <span className="text-[13px] text-success">{m.alert_sent({ device })}</span>}
      <ErrorNote error={otherError(restore.error)} />
    </>
  );
}

function AlertRow({ alert, ...props }: Props & { alert: Alert }) {
  const client = useQueryClient();
  const { game } = props;
  const dismiss = useMutation({
    mutationFn: () => api.dismissAlert(alert.id),
    onSuccess: () => client.invalidateQueries({ queryKey: ["game", game.id] }),
  });
  const { playedOn, version } = bringBack(game, alert.lostVersion);
  return (
    <section
      role="alert"
      aria-label={m.alert_title()}
      className="flex flex-col gap-3 rounded-lg border border-warning-border bg-warning-muted px-4 py-3.5"
    >
      <div className="flex gap-3">
        <HistoryIcon className="mt-0.5 size-4 shrink-0 text-warning" />
        <div className="flex flex-col gap-0.5 text-sm text-muted-foreground">
          <h2 className="font-medium text-warning">{m.alert_title()}</h2>
          <p>
            {m.alert_text({
              device: alert.deviceName,
              when: alert.lostAt ? dateTime(alert.lostAt) : "–",
            })}
          </p>
          {playedOn && <p>{m.alert_played_on()}</p>}
          {/* The current state changes only if another one is loaded. */}
          {game.mode === "sync" && version !== game.head && <p>{m.restore_continues()}</p>}
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 pl-7">
        <Restore alert={alert} {...props} />
        <Button size="sm" variant="ghost" disabled={dismiss.isPending} onClick={() => dismiss.mutate()}>
          {m.alert_dismiss()}
        </Button>
        <ErrorNote error={dismiss.error} />
      </div>
    </section>
  );
}

/** Newer saves another program replaced with older ones, and the way back. */
export function OverwriteAlerts(props: Props) {
  return (
    <>
      {props.game.alerts.map((a) => (
        <AlertRow key={a.id} alert={a} {...props} />
      ))}
    </>
  );
}
