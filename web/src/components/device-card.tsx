import { useQuery } from "@tanstack/react-query";
import { MonitorIcon } from "lucide-react";
import type { Device } from "@/bindings/Device";
import { AgentUpdate } from "@/components/agent-update";
import { DeviceManage } from "@/components/device-manage";
import { Badge } from "@/components/ui/badge";
import { Card } from "@/components/ui/card";
import { Dot } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { deviceAnchor } from "@/lib/device-anchor";
import { clockTime, relative } from "@/lib/format";
import { namesById } from "@/lib/game-name";
import { useNow } from "@/lib/use-now";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";

function StatusBadge({ device }: { device: Device }) {
  if (device.playing)
    return (
      <Badge variant="info">
        <Dot className="size-1.5 bg-primary" /> {m.device_playing()}
      </Badge>
    );
  if (device.online)
    return (
      <Badge variant="success">
        <Dot className="size-1.5 bg-success" /> {m.device_online()}
      </Badge>
    );
  return <Badge variant="outline">{m.device_offline()}</Badge>;
}

/** What the device is doing now, in one line. */
function doing(device: Device, name: (game: string) => string, now: Date): string {
  if (device.playing)
    return m.device_playing_since({
      game: name(device.playing),
      since: device.playingSince ? clockTime(device.playingSince) : "–",
    });
  if (device.online) return m.device_idle_online();
  return m.device_last_seen({ when: device.lastSeen ? relative(device.lastSeen, now) : "–" });
}

/** A device's status first: online, what it plays, its agent; the rare settings in a dialog. */
export function DeviceCard({ device }: { device: Device }) {
  const now = useNow();
  const games = useQuery({ queryKey: ["games"], queryFn: api.games });
  const id = deviceAnchor(device.id);
  return (
    <Card
      className={cn("flex flex-col gap-3 p-5", device.playing && "border-primary/50")}
      aria-labelledby={id}
    >
      <div className="flex items-start gap-3">
        <span className="flex size-10 shrink-0 items-center justify-center rounded-lg bg-raised">
          <MonitorIcon className="size-5" />
        </span>
        <div className="flex min-w-0 flex-1 flex-col gap-0.5">
          <h2 id={id} className="scroll-mt-10 truncate font-semibold">
            {device.name}
          </h2>
          <span className="text-[13px] text-muted-foreground">
            {m.device_meta({ version: device.agentVersion, os: device.os || device.hostname })}
          </span>
        </div>
        <StatusBadge device={device} />
      </div>
      <p className={cn("text-sm", device.playing ? "font-medium" : "text-subtle-foreground")}>
        {doing(device, namesById(games.data), now)}
      </p>
      {(device.stellwerkAgent || device.laufzeit || device.pendingConflicts > 0) && (
        <div className="flex flex-wrap gap-1.5">
          {device.pendingConflicts > 0 && (
            <Badge variant="warning">{m.device_branches({ n: device.pendingConflicts })}</Badge>
          )}
          {device.stellwerkAgent && <Badge variant="outline">{m.detected_stellwerk()}</Badge>}
          {device.laufzeit && <Badge variant="outline">{m.detected_laufzeit()}</Badge>}
        </div>
      )}
      <AgentUpdate device={device} />
      <div className="mt-auto">
        <DeviceManage device={device} />
      </div>
    </Card>
  );
}
