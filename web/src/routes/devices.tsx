import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { ActivityList } from "@/components/activity-list";
import { UpdateAll } from "@/components/agent-update";
import { DeviceCard } from "@/components/device-card";
import { PairDialog } from "@/components/pair-dialog";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardTitle } from "@/components/ui/card";
import { PageHeader, Skeleton } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { live } from "@/lib/live";
import { copyLabel, useCopy } from "@/lib/use-copy";
import { m } from "@/paraglide/messages";

export const Route = createFileRoute("/devices")({ component: Devices });

const LAUNCH_OPTION = "spielstand-agent launch %command%";

function Devices() {
  const devices = useQuery({ queryKey: ["devices"], queryFn: api.devices, ...live() });
  const activity = useQuery({
    queryKey: ["activity", 8],
    queryFn: () => api.activity(8),
    ...live(),
  });
  const { state: copyState, copy } = useCopy();

  return (
    <>
      <PageHeader title={m.nav_devices()} description={m.devices_subtitle()}>
        <UpdateAll devices={devices.data ?? []} />
        <PairDialog>
          <Button>{m.devices_add()}</Button>
        </PairDialog>
      </PageHeader>

      {!devices.data ? (
        <Skeleton className="h-48" />
      ) : devices.data.length === 0 ? (
        <Card className="p-6 text-center text-muted-foreground">{m.devices_empty()}</Card>
      ) : (
        <div className="grid grid-cols-[repeat(auto-fit,minmax(300px,1fr))] gap-4">
          {devices.data.map((d) => (
            <DeviceCard key={d.id} device={d} />
          ))}
        </div>
      )}

      <Card className="flex flex-wrap items-center gap-3 p-5">
        <div className="flex min-w-72 flex-1 flex-col gap-0.5">
          <CardTitle>{m.launch_title()}</CardTitle>
          <CardDescription>{m.launch_text()}</CardDescription>
        </div>
        <code className="rounded-md border bg-background px-3 py-2 font-mono text-[13px]">
          {LAUNCH_OPTION}
        </code>
        <Button variant="outline" size="sm" onClick={() => copy(LAUNCH_OPTION)}>
          {copyLabel(copyState)}
        </Button>
      </Card>

      <Card>
        <CardContent className="flex flex-col gap-2">
          <CardTitle>{m.activity_title()}</CardTitle>
          {!activity.data ? (
            <Skeleton className="h-32" />
          ) : activity.data.length === 0 ? (
            <p className="py-4 text-center text-sm text-muted-foreground">{m.activity_empty()}</p>
          ) : (
            <ActivityList items={activity.data} />
          )}
        </CardContent>
      </Card>
    </>
  );
}
