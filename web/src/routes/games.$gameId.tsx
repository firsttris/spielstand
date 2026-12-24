import { useQuery, useQueryClient } from "@tanstack/react-query";
import { createFileRoute, Link } from "@tanstack/react-router";
import { useState } from "react";
import type { GameDetail } from "@/bindings/GameDetail";
import { OverwriteAlerts } from "@/components/game/alerts";
import { ConflictChooser } from "@/components/game/conflict";
import { GameSettings } from "@/components/game/game-settings";
import { Locations } from "@/components/game/locations";
import { StateChanged } from "@/components/game/state-changed";
import { Trash } from "@/components/game/trash";
import { VersionList } from "@/components/game/version-list";
import { VersionPanel } from "@/components/game/version-panel";
import { modeName } from "@/components/mode-label";
import { Badge } from "@/components/ui/badge";
import { GameCover } from "@/components/ui/game-cover";
import { Skeleton } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { hasCode } from "@/lib/errors";
import { bytes } from "@/lib/format";
import { gameName } from "@/lib/game-name";
import { live } from "@/lib/live";
import { useShownVersion, useTargetDevice } from "@/lib/load-choice";
import { viewLocation } from "@/lib/locations";
import { seenOf } from "@/lib/seen";
import { m } from "@/paraglide/messages";

export const Route = createFileRoute("/games/$gameId")({ component: GamePage });

/** One page per game: what was chosen on it does not carry over to another game's. */
function GamePage() {
  const { gameId } = Route.useParams();
  return <Game key={gameId} gameId={gameId} />;
}

/** `null` when the server says there is no such game. A page already shown stays, like after any
 * other error, with what was typed on it. */
async function gameOrNull(id: string, shown: GameDetail | null | undefined): Promise<GameDetail | null> {
  try {
    return await api.game(id);
  } catch (e) {
    if (hasCode(e, "notFound") && !shown) return null;
    throw e;
  }
}

function Game({ gameId }: { gameId: string }) {
  const client = useQueryClient();
  const game = useQuery({
    queryKey: ["game", gameId],
    queryFn: () => gameOrNull(gameId, client.getQueryData(["game", gameId])),
    ...live(),
  });
  const devices = useQuery({ queryKey: ["devices"], queryFn: api.devices, ...live() });
  const [current, showVersion] = useShownVersion(game.data?.versions ?? []);
  const [device, chooseDevice] = useTargetDevice(
    devices.data ?? [],
    devices.isFetchedAfterMount || !devices.isStale,
  );
  // A choice or load was refused because the game moved on; said here, above what reloaded.
  const [changed, setChanged] = useState(false);
  const onStateChanged = () => setChanged(true);

  if (game.data === null) return <p className="text-muted-foreground">{m.game_missing()}</p>;
  const g = game.data;
  if (!g) return <Skeleton className="h-96" />;

  const total = g.versions.reduce((sum, v) => sum + v.meta.blobSize, 0);
  const head = g.versions.find((v) => v.isHead);
  const behind = g.locations.filter((l) => viewLocation(l).standing === "behind").length;

  return (
    <>
      <nav
        aria-label={m.breadcrumb()}
        className="flex items-center gap-1.5 text-[13px] text-muted-foreground"
      >
        <Link to="/games" className="hover:text-foreground">
          {m.nav_games()}
        </Link>
        <span aria-hidden="true">/</span>
        <span className="text-foreground">{gameName(g)}</span>
      </nav>

      <header className="flex flex-wrap items-center gap-4">
        <GameCover game={g} title={gameName(g)} size="lg" priority />
        <div className="flex min-w-44 flex-1 flex-col gap-1.5">
          <h1 className="text-2xl font-semibold tracking-tight">{gameName(g)}</h1>
          <div className="flex flex-wrap items-center gap-1.5">
            {g.conflict ? (
              <Badge variant="warning">{m.status_conflict()}</Badge>
            ) : g.alerts.length > 0 ? (
              <Badge variant="warning">{m.status_overwritten()}</Badge>
            ) : g.playingOn ? (
              <Badge variant="info">{m.status_playing({ device: g.playingOn })}</Badge>
            ) : behind > 0 ? (
              <Badge>{m.head_behind({ n: behind })}</Badge>
            ) : head ? (
              <Badge variant="success">{m.head_on({ n: head.onDevices.length })}</Badge>
            ) : (
              <Badge variant="outline">{m.status_imported()}</Badge>
            )}
            <span className="text-[13px] text-muted-foreground">
              {m.versions_count({ n: g.versions.length })} · {bytes(total)} · {modeName(g.mode)}
            </span>
          </div>
        </div>
        <GameSettings game={g} />
      </header>

      {changed && <StateChanged onClose={() => setChanged(false)} />}
      <OverwriteAlerts
        alerts={g.alerts}
        devices={devices.data ?? []}
        seen={seenOf(g)}
        onStateChanged={onStateChanged}
      />
      {g.conflict && <ConflictChooser game={g} onStateChanged={onStateChanged} />}

      <div className="flex flex-wrap items-start gap-5">
        <VersionList
          versions={g.versions}
          openBranches={g.openBranches}
          selected={current?.meta.id}
          onSelect={showVersion}
        />
        {current && (
          <VersionPanel
            key={current.meta.id}
            game={g}
            row={current}
            target={{ devices: devices.data ?? [], device, choose: chooseDevice }}
            onStateChanged={onStateChanged}
          />
        )}
      </div>

      <Trash game={g.id} />
      <Locations game={g} />
    </>
  );
}
