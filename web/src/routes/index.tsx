import { useQuery } from "@tanstack/react-query";
import { createFileRoute, Link } from "@tanstack/react-router";
import { MonitorIcon } from "lucide-react";
import { GameTable } from "@/components/game-table";
import { NeedsCard } from "@/components/needs-card";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { PageHeader, Skeleton } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { listed, needs, notEverywhere } from "@/lib/needs";
import { statusLine } from "@/lib/status-line";
import { m } from "@/paraglide/messages";

export const Route = createFileRoute("/")({ component: Overview });

function Overview() {
  const overview = useQuery({ queryKey: ["overview"], queryFn: api.overview, refetchInterval: 5_000 });
  const games = useQuery({ queryKey: ["games"], queryFn: api.games, refetchInterval: 5_000 });
  const devices = useQuery({ queryKey: ["devices"], queryFn: api.devices, refetchInterval: 5_000 });
  const o = overview.data;

  return (
    <>
      <PageHeader title={m.nav_overview()} description={o ? statusLine(o) : "…"}>
        <Button variant="outline" asChild>
          <Link to="/devices">
            <MonitorIcon /> {m.devices_add()}
          </Link>
        </Button>
      </PageHeader>

      {o && games.data && devices.data ? (
        <NeedsCard
          needs={needs(games.data, devices.data, o.mirror)}
          outOfStep={notEverywhere(games.data)}
          serverVersion={o.version}
        />
      ) : (
        <Skeleton className="h-24" />
      )}

      <Card>
        <CardHeader>
          <div className="flex flex-col gap-0.5">
            <CardTitle>{m.recent_title()}</CardTitle>
            <CardDescription>{m.recent_text()}</CardDescription>
          </div>
          <Link to="/games" className="ml-auto text-[13px] text-muted-foreground hover:text-foreground">
            {m.recent_all()} →
          </Link>
        </CardHeader>
        <CardContent className="px-3">
          {games.data ? <GameTable games={listed(games.data).slice(0, 8)} /> : <Skeleton className="h-48" />}
        </CardContent>
      </Card>
    </>
  );
}
