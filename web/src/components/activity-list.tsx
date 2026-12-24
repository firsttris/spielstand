import { useQuery } from "@tanstack/react-query";
import type { Activity } from "@/bindings/Activity";
import type { EventKind } from "@/bindings/EventKind";
import { Badge } from "@/components/ui/badge";
import { GameCover } from "@/components/ui/game-cover";
import { type DayGroup, groupByDay } from "@/lib/activity";
import { api } from "@/lib/api";
import { clockTime, dayName } from "@/lib/format";
import { namesById } from "@/lib/game-name";
import { useNow } from "@/lib/use-now";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";

const eventText: Record<EventKind, () => string> = {
  uploaded: m.event_uploaded,
  branched: m.event_branched,
  keptOwn: m.event_kept_own,
  resolved: m.event_resolved,
  keptBoth: m.event_kept_both,
  restoreRequested: m.event_restore_requested,
  started: m.event_started,
  stopped: m.event_stopped,
  paired: m.event_paired,
  removed: m.event_removed,
  imported: m.event_imported,
  overwritten: m.event_overwritten,
  modeChanged: m.event_mode_changed,
  customGameChanged: m.event_custom_game_changed,
  other: m.event_other,
};

function dayLabel(group: DayGroup<Activity>, now: Date): string {
  if (group.daysAgo === 0) return m.activity_today();
  if (group.daysAgo === 1) return m.activity_yesterday();
  return dayName(group.items[0]?.item.at ?? group.day, now);
}

/** Events, newest first, under one heading per day; a time stands only where it changes. On a phone
 * the time and the device stand under the text, which then has the width for itself. */
export function ActivityList({
  items,
  heading: Heading = "h3",
  className,
}: {
  items: Activity[];
  /** h2 where the list is the page's content, h3 inside a card with its own title. */
  heading?: "h2" | "h3";
  className?: string;
}) {
  const now = useNow();
  const games = useQuery({ queryKey: ["games"], queryFn: api.games });
  const byId = new Map((games.data ?? []).map((g) => [g.id, g]));
  const name = namesById(games.data);
  return (
    <div className={cn("flex flex-col gap-4", className)}>
      {groupByDay(items, now).map((group) => (
        <section key={group.day} aria-labelledby={`day-${group.day}`} className="flex flex-col">
          <Heading id={`day-${group.day}`} className="pb-1 text-xs font-medium text-muted-foreground">
            {dayLabel(group, now)}
          </Heading>
          <ol className="flex flex-col">
            {group.items.map(({ item: a, showTime }) => {
              const game = a.game ? byId.get(a.game) : undefined;
              return (
                <li
                  key={a.id}
                  className="grid grid-cols-[24px_auto_1fr] items-center gap-x-3 gap-y-0.5 border-t border-border/60 py-2 text-sm first:border-0 sm:flex"
                >
                  <time
                    dateTime={a.at}
                    className={cn(
                      "col-start-2 row-start-2 shrink-0 font-mono text-xs tabular-nums text-muted-foreground sm:w-12",
                      !showTime && "sm:invisible",
                    )}
                  >
                    {clockTime(a.at)}
                  </time>
                  {game ? (
                    <span className="col-start-1 row-span-2 row-start-1">
                      <GameCover game={game} title={name(game.id)} size="xs" />
                    </span>
                  ) : (
                    <span className="w-6 shrink-0" aria-hidden="true" />
                  )}
                  <span className="col-span-2 col-start-2 row-start-1 min-w-0 flex-1">
                    {a.game && <span className="font-medium">{name(a.game)}: </span>}
                    {eventText[a.kind]()}
                  </span>
                  {a.deviceName && (
                    <Badge className="col-start-3 row-start-2 h-5 shrink-0 justify-self-start px-1.5 text-[11px]">
                      {a.deviceName}
                    </Badge>
                  )}
                </li>
              );
            })}
          </ol>
        </section>
      ))}
    </div>
  );
}
