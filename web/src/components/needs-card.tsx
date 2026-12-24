import { Link } from "@tanstack/react-router";
import { CheckIcon, ChevronRightIcon, CloudOffIcon, MonitorUpIcon } from "lucide-react";
import { useState } from "react";
import type { GameSummary } from "@/bindings/GameSummary";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Card } from "@/components/ui/card";
import { GameCover } from "@/components/ui/game-cover";
import { deviceAnchor } from "@/lib/device-anchor";
import { gameName } from "@/lib/game-name";
import type { Need } from "@/lib/needs";
import { remember, remembered } from "@/lib/remembered";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";

/** The warning colour sits on the button only; the row itself stays calm. An update has none: nothing
 * is in danger. */
const actionClass =
  "border-warning-border bg-warning-muted text-warning hover:bg-warning-muted/70 hover:text-warning";

const openKey = "spielstand.needs-open";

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
    const { devices } = need;
    const only = devices.length === 1 ? devices[0] : undefined;
    return (
      <li className="flex flex-wrap items-center gap-3 border-t py-3 first:border-0">
        <span className="flex h-12 w-8 shrink-0 items-center justify-center rounded-md bg-raised text-muted-foreground">
          <MonitorUpIcon className="size-4" />
        </span>
        <p className="min-w-48 flex-1 text-sm">
          {only
            ? m.needs_update({ device: only.name, from: only.agentVersion, to: serverVersion })
            : m.needs_updates({ devices: devices.map((d) => d.name).join(", "), to: serverVersion })}
        </p>
        <Button size="sm" variant="outline" asChild>
          <Link to="/devices" hash={only && deviceAnchor(only.id)}>
            {only ? m.needs_update_action() : m.needs_updates_action()}
          </Link>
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

/** Everything only the person can settle, one row per case; or a calm line. */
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
  return <OpenNeeds needs={needs} serverVersion={serverVersion} />;
}

const needKey = (n: Need): string => {
  if (n.kind === "mirror") return "mirror";
  return n.kind === "update" ? "update" : `${n.kind}-${n.game.id}`;
};

const rememberedOpen = (): boolean | undefined => {
  const kept = remembered(openKey);
  return kept === null ? undefined : kept === "true";
};

/** The heading with the count folds the rows in and out; the browser remembers which. Until someone
 * did, they are open only with a conflict among them: nothing goes on before it is answered. For the
 * rest the count says enough, and the games start further up. */
function OpenNeeds({ needs, serverVersion }: { needs: Need[]; serverVersion: string }) {
  const [chosen, setChosen] = useState(rememberedOpen);
  const open = chosen ?? needs.some((n) => n.kind === "conflict");
  const toggle = () => {
    setChosen(!open);
    remember(openKey, String(!open));
  };
  return (
    <Card aria-labelledby="needs-title">
      <h2 className="text-base font-semibold leading-tight">
        <button
          type="button"
          aria-expanded={open}
          aria-controls="needs-list"
          onClick={toggle}
          className="flex w-full cursor-pointer items-center gap-2 rounded-xl px-6 py-4 text-left hover:bg-raised focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50"
        >
          <span id="needs-title">{m.needs_title()}</span>{" "}
          <Badge variant="warning" className="tabular-nums">
            {needs.length}
          </Badge>
          <ChevronRightIcon
            aria-hidden="true"
            className={cn(
              "ml-auto size-4 shrink-0 text-muted-foreground transition-transform motion-reduce:transition-none",
              open && "rotate-90",
            )}
          />
        </button>
      </h2>
      <ul id="needs-list" hidden={!open} className="px-6 pb-2">
        {needs.map((n) => (
          <NeedRow key={needKey(n)} need={n} serverVersion={serverVersion} />
        ))}
      </ul>
    </Card>
  );
}
