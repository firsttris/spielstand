import { Link } from "@tanstack/react-router";
import { MonitorIcon } from "lucide-react";
import type { GameSummary } from "@/bindings/GameSummary";
import { SortHeader, sortLabels } from "@/components/game-sort";
import { GameStatus } from "@/components/status";
import { GameCover } from "@/components/ui/game-cover";
import { relative } from "@/lib/format";
import { gameName } from "@/lib/game-name";
import { type GameSort, type SortKey, sortKeys } from "@/lib/game-sort";
import { useNow } from "@/lib/use-now";
import { m } from "@/paraglide/messages";

const head = "px-3 py-2 text-left text-xs font-medium text-muted-foreground";
const cell = "sm:px-3 sm:py-2.5";
/** What stands under the name on a phone, small and in a row; from sm on a column of its own. */
const detail = "text-xs text-muted-foreground sm:text-sm sm:text-foreground";

/** How the table is sorted and what a click on a column head does; without it the heads are plain. */
type Sorting = { sort: GameSort; onSort: (key: SortKey) => void };

/** Games as a table; the whole row is clickable through a stretched link in the first cell. On a phone
 * the columns do not fit side by side: each row wraps, the status first under the name. */
export function GameTable({ games, sorting }: { games: GameSummary[]; sorting?: Sorting }) {
  const now = useNow();
  if (games.length === 0)
    return <p className="px-3 py-6 text-center text-sm text-muted-foreground">{m.games_empty()}</p>;
  return (
    <div className="sm:overflow-x-auto">
      <table className="block w-full border-collapse sm:table sm:min-w-[640px]" aria-label={m.nav_games()}>
        <thead className={sorting ? "block sm:table-header-group" : "sr-only sm:not-sr-only"}>
          <tr className="flex flex-wrap border-b sm:table-row">
            {sortKeys.map((column) =>
              sorting ? (
                <SortHeader key={column} column={column} {...sorting} className={head} />
              ) : (
                <th key={column} className={head}>
                  {sortLabels[column]()}
                </th>
              ),
            )}
          </tr>
        </thead>
        <tbody className="block sm:table-row-group">
          {games.map((g) => (
            <tr
              key={g.id}
              className="relative flex flex-wrap items-center gap-x-2.5 gap-y-1 border-b border-border/50 py-2.5 pr-3 pl-14 last:border-0 hover:bg-accent/50 sm:table-row"
            >
              <td className={`${cell} -ml-11 min-w-0 basis-[calc(100%+44px)] sm:ml-0`}>
                <span className="flex min-w-0 items-center gap-3">
                  <GameCover game={g} title={gameName(g)} />
                  <span className="flex min-w-0 flex-col">
                    <Link
                      to="/games/$gameId"
                      params={{ gameId: g.id }}
                      className="truncate font-medium after:absolute after:inset-0 after:rounded-md focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring focus-visible:after:ring-inset"
                    >
                      {gameName(g)}
                    </Link>
                    <span className="text-xs text-muted-foreground">
                      {m.versions_count({ n: g.versions })}
                    </span>
                  </span>
                </span>
              </td>
              <td className={`${cell} ${detail} order-3`}>
                <span className="flex items-center gap-1.5">
                  <MonitorIcon className="size-3.5 text-muted-foreground" /> {g.headDeviceName ?? "–"}
                </span>
              </td>
              <td className={`${cell} ${detail} order-2`}>
                {g.head ? relative(g.head.createdAt, now) : "–"}
              </td>
              <td className={`${cell} order-1`}>
                <GameStatus game={g} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
