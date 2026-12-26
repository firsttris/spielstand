import { useQuery } from "@tanstack/react-query";
import { MonitorIcon } from "lucide-react";
import type { ReactNode } from "react";
import type { Device } from "@/bindings/Device";
import { AgentFact } from "@/components/agent-update";
import { DeviceManage } from "@/components/device-manage";
import { Card } from "@/components/ui/card";
import { Dot } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { deviceAnchor } from "@/lib/device-anchor";
import { clockTime, relative } from "@/lib/format";
import { namesById } from "@/lib/game-name";
import { useNow } from "@/lib/use-now";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";

// Name and state on top, then the same lines in the same order on every card, each with its label.
// A line is as high on every card of a row (subgrid), so the eye finds the same thing at the same
// place. What there is to do stands in the line it is about. Stellwerk's device cards are built the
// same way.

/** The card's six rows (its head and five lines) are rows of this grid. */
export function DeviceCards({ devices }: { devices: readonly Device[] }) {
  return (
    <div className="-mb-4 grid grid-cols-[repeat(auto-fill,minmax(min(100%,320px),1fr))] gap-x-4">
      {devices.map((device) => (
        <DeviceCard key={device.id} device={device} />
      ))}
    </div>
  );
}

function State({ device }: { device: Device }) {
  const { text, color, dot } = device.playing
    ? { text: m.device_playing(), color: "text-info", dot: "bg-info" }
    : device.online
      ? { text: m.device_online(), color: "text-success", dot: "bg-success" }
      : { text: m.device_offline(), color: "text-muted-foreground", dot: "bg-muted-foreground" };
  return (
    <span className={cn("flex items-center gap-1.5 text-[13px] font-medium", color)}>
      <Dot className={cn("size-1.5", dot)} /> {text}
    </span>
  );
}

/** What the device is doing now, in one line. */
function doing(device: Device, name: (game: string) => string): string {
  if (device.playing)
    return m.device_playing_since({
      game: name(device.playing),
      since: device.playingSince ? clockTime(device.playingSince) : "–",
    });
  return device.online ? m.device_idle_online() : m.device_not_connected();
}

function lastSeen(device: Device, now: Date): string {
  if (device.online) return m.device_seen_now();
  return device.lastSeen ? relative(device.lastSeen, now) : "–";
}

/** One line of a card: its label, then what it says. */
function Line({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="grid min-h-9 grid-cols-[4.5rem_minmax(0,1fr)] items-baseline gap-3 border-t py-2 pointer-coarse:min-h-11 pointer-coarse:py-3">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3 gap-y-1 text-[13px] leading-5">
        {children}
      </dd>
    </div>
  );
}

function DeviceCard({ device }: { device: Device }) {
  const now = useNow();
  const games = useQuery({ queryKey: ["games"], queryFn: api.games });
  const id = deviceAnchor(device.id);
  const alsoThere = [
    device.stellwerkAgent && m.detected_stellwerk(),
    device.laufzeit && m.detected_laufzeit(),
  ].filter(Boolean);
  return (
    <Card
      className={cn(
        "row-span-6 mb-4 grid grid-rows-subgrid gap-0 px-5 pt-5 pb-3",
        device.playing && "border-primary/50",
      )}
      aria-labelledby={id}
    >
      <div className="flex min-w-0 items-start gap-3 pb-4">
        <span className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-raised">
          <MonitorIcon className="size-5" />
        </span>
        <div className="flex min-w-0 flex-1 flex-col">
          <h2 id={id} className="scroll-mt-10 truncate leading-6 font-semibold">
            {device.name}
          </h2>
          <State device={device} />
        </div>
        <DeviceManage device={device} />
      </div>
      <dl className="row-span-5 grid grid-rows-subgrid gap-0">
        <Line label={m.device_line_now()}>{doing(device, namesById(games.data))}</Line>
        <Line label={m.device_line_conflicts()}>
          <span className={cn(device.pendingConflicts > 0 && "font-medium text-warning")}>
            {device.pendingConflicts > 0
              ? m.device_branches({ n: device.pendingConflicts })
              : m.device_no_conflicts()}
          </span>
        </Line>
        <Line label={m.device_line_agent()}>
          <AgentFact device={device} />
        </Line>
        <Line label={m.device_line_seen()}>{lastSeen(device, now)}</Line>
        <Line label={m.device_line_system()}>
          {device.os || device.hostname}
          {alsoThere.length > 0 && (
            <span className="text-xs text-muted-foreground">{alsoThere.join(" · ")}</span>
          )}
        </Line>
      </dl>
    </Card>
  );
}
