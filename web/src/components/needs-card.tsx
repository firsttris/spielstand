import { Link } from "@tanstack/react-router";
import { CheckIcon, CloudOffIcon, MonitorUpIcon } from "lucide-react";
import type { GameSummary } from "@/bindings/GameSummary";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card";
import { GameCover } from "@/components/ui/game-cover";
import { gameName } from "@/lib/game-name";
import type { Need } from "@/lib/needs";
import { m } from "@/paraglide/messages";

/** The warning colour sits on the button only; the row itself stays calm. */
const actionClass =
  "border-warning-border bg-warning-muted text-warning hover:bg-warning-muted/70 hover:text-warning";

type GameNeed = Extract<Need, { game: GameSummary }>["kind"];

const gameNeed: Record<GameNeed, (g: GameSummary) => { text: string; action: string }> = {
  conflict: (g) => ({ text: m.needs_conflict({ game: gameName(g) }), action: m.needs_conflict_action() }),
  overwritten: (g) => ({
    text: m.needs_overwritten({ game: gameName(g) }),
    action: m.needs_overwritten_action(),
  }),
  stuck: (g) => ({
    text: m.needs_stuck({ game: gameName(g), devices: g.stuck.join(", ") }),
    action: m.needs_stuck_action(),
  }),
};

function NeedRow({ need, serverVersion }: { need: Need; serverVersion: string }) {
  if (need.kind === "mirror") {
    return (
      <li className="flex flex-wrap items-center gap-3 border-t py-3 first:border-0">
        <span className="flex h-12 w-8 shrink-0 items-center justify-center rounded-md bg-raised text-muted-foreground">
          <CloudOffIcon className="size-4" />
        </span>
        <p className="min-w-48 flex-1 text-sm">{m.needs_mirror({ error: need.error })}</p>
        <Button size="sm" variant="outline" className={actionClass} asChild>
          <Link to="/settings" search={{ tab: "data" }}>
            {m.needs_mirror_action()}
          </Link>
        </Button>
      </li>
    );
  }
  if (need.kind === "update") {
    const d = need.device;
    return (
      <li className="flex flex-wrap items-center gap-3 border-t py-3 first:border-0">
        <span className="flex h-12 w-8 shrink-0 items-center justify-center rounded-md bg-raised text-muted-foreground">
          <MonitorUpIcon className="size-4" />
        </span>
        <p className="min-w-48 flex-1 text-sm">
          {m.needs_update({ device: d.name, from: d.agentVersion, to: serverVersion })}
        </p>
        <Button size="sm" variant="outline" className={actionClass} asChild>
          <Link to="/devices">{m.needs_update_action()}</Link>
        </Button>
      </li>
    );
  }
  const g = need.game;
  const { text, action } = gameNeed[need.kind](g);
  return (
    <li className="flex flex-wrap items-center gap-3 border-t py-3 first:border-0">
      <GameCover game={g} title={gameName(g)} />
      <p className="min-w-48 flex-1 text-sm">{text}</p>
      <Button size="sm" variant="outline" className={actionClass} asChild>
        <Link to="/games/$gameId" params={{ gameId: g.id }}>
          {action}
        </Link>
      </Button>
    </li>
  );
}

/** One card with everything only the person can settle, one row per case; or a calm line. */
export function NeedsCard({
  needs,
  outOfStep,
  serverVersion,
}: {
  needs: Need[];
  /** Games that are not at the current state on every device. */
  outOfStep: number;
  serverVersion: string;
}) {
  if (needs.length === 0) {
    return (
      <Card className="flex items-center gap-3 px-6 py-4">
        <span className="flex size-8 shrink-0 items-center justify-center rounded-full bg-success-muted text-success">
          <CheckIcon className="size-4" />
        </span>
        <p className="text-sm">
          <span className="font-medium">{outOfStep ? m.overview_calm() : m.overview_synced()}</span>{" "}
          <span className="text-muted-foreground">
            {outOfStep ? m.overview_out_of_step({ n: outOfStep }) : m.overview_synced_text()}
          </span>
        </p>
      </Card>
    );
  }
  return (
    <Card aria-labelledby="needs-title">
      <CardHeader>
        <CardTitle id="needs-title">{m.needs_title()}</CardTitle>
      </CardHeader>
      <CardContent className="pt-2 pb-2">
        <ul>
          {needs.map((n) => (
            <NeedRow
              key={
                n.kind === "update"
                  ? `update-${n.device.id}`
                  : n.kind === "mirror"
                    ? "mirror"
                    : `${n.kind}-${n.game.id}`
              }
              need={n}
              serverVersion={serverVersion}
            />
          ))}
        </ul>
      </CardContent>
    </Card>
  );
}
