import { useMutation, useQuery } from "@tanstack/react-query";
import type { Device } from "@/bindings/Device";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { ErrorNote } from "@/components/ui/error-note";
import { api } from "@/lib/api";
import { errorText } from "@/lib/errors";
import { live } from "@/lib/live";
import { copyLabel, useCopy } from "@/lib/use-copy";
import { m } from "@/paraglide/messages";

/** The devices whose agent can be updated from here right now. */
const updatable = (devices: readonly Device[]) =>
  devices.filter((d) => d.outdated && d.canUpdate && d.online && !d.playing);

/** One click for every agent that can be updated now; from two on, one alone has its own button. */
export function UpdateAll({ devices }: { devices: readonly Device[] }) {
  const ready = updatable(devices);
  const update = useMutation({
    mutationFn: () => Promise.all(ready.map((d) => api.updateDevice(d.id))),
  });
  // Said until the last one is back with its new version.
  if (update.isSuccess && ready.length > 0)
    return (
      <span role="status" className="self-center text-[13px] text-muted-foreground">
        {m.update_all_sent()}
      </span>
    );
  if (ready.length < 2) return null;
  return (
    <>
      <Button variant="outline" onClick={() => update.mutate()} disabled={update.isPending}>
        {m.update_all({ n: ready.length })}
      </Button>
      <ErrorNote error={update.error} className="w-full" />
    </>
  );
}

/** In the line of the agent: small enough for it, still easy to hit with a finger. */
const ACTION =
  "cursor-pointer rounded-sm font-medium text-link underline-offset-4 hover:underline focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring disabled:cursor-default disabled:text-muted-foreground disabled:no-underline pointer-coarse:-my-3 pointer-coarse:py-3";

/** The agent's version; when the server's is newer, both and the way to get it. */
export function AgentFact({ device }: { device: Device }) {
  const overview = useQuery({ queryKey: ["overview"], queryFn: api.overview, ...live(10_000) });
  if (!device.outdated)
    return <span className="font-mono text-xs leading-5">{device.agentVersion || "–"}</span>;
  return (
    <>
      <span className="font-mono text-xs leading-5 whitespace-nowrap text-warning">
        {device.agentVersion} → {overview.data?.version ?? "…"}
      </span>
      {device.canUpdate ? (
        <UpdateNow device={device} />
      ) : (
        <UpdateCommand command={overview.data?.updateCommand ?? "…"} device={device} />
      )}
    </>
  );
}

/** Updates the agent with a click; says when, if that is not now. */
function UpdateNow({ device }: { device: Device }) {
  const update = useMutation({ mutationFn: () => api.updateDevice(device.id) });
  const later = device.playing ? m.update_after_game() : device.online ? null : m.update_when_online();
  if (later) return <span className="text-xs text-muted-foreground">{later}</span>;
  return (
    <>
      <button
        type="button"
        className={ACTION}
        onClick={() => update.mutate()}
        // Not after it was sent: the agent may fail to update, and only its PC says so.
        disabled={update.isPending}
        title={m.update_hint()}
      >
        {m.update_button()}
      </button>
      <span role="status" className="basis-full text-xs text-muted-foreground empty:sr-only">
        {update.isError && errorText(update.error)}
        {update.isSuccess && m.update_sent()}
      </span>
    </>
  );
}

/** For an agent that cannot update itself yet: the command to run once on the PC. */
function UpdateCommand({ command, device }: { command: string; device: Device }) {
  const { state: copyState, copy } = useCopy();
  return (
    <Dialog>
      <DialogTrigger className={ACTION}>{m.update_command()}</DialogTrigger>
      <DialogContent>
        <div className="flex flex-col gap-1 pr-6">
          <DialogTitle>{m.update_command_title({ device: device.name })}</DialogTitle>
          <DialogDescription>{m.update_manual()}</DialogDescription>
        </div>
        <div className="flex flex-wrap items-center gap-2 text-[13px]">
          <code
            // The command scrolls sideways on a narrow screen; the keyboard reaches it only with a tab stop
            // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrollable region must be focusable
            tabIndex={0}
            className="min-w-0 flex-1 overflow-x-auto rounded-md border bg-background px-2 py-1.5 font-mono whitespace-nowrap focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring"
          >
            {command}
          </code>
          <Button variant="outline" size="sm" onClick={() => copy(command)}>
            {copyLabel(copyState)}
          </Button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
