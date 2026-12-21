import { Link } from "@tanstack/react-router";
import type { GameSummary } from "@/bindings/GameSummary";
import { GameStatus } from "@/components/status";
import { GameCover } from "@/components/ui/game-cover";
import { gameName } from "@/lib/game-name";
import { m } from "@/paraglide/messages";

/** Games as a grid of covers; each tile is clickable through a stretched link on the name. */
export function GameGrid({ games }: { games: GameSummary[] }) {
  if (games.length === 0)
    return <p className="px-3 py-6 text-center text-sm text-muted-foreground">{m.games_empty()}</p>;
  return (
    <ul className="grid grid-cols-[repeat(auto-fill,minmax(150px,1fr))] gap-4 p-1" aria-label={m.nav_games()}>
      {games.map((g) => (
        <li key={g.id} className="relative flex flex-col gap-2 rounded-lg p-2 hover:bg-accent/50">
          <GameCover game={g} title={gameName(g)} className="aspect-[2/3] h-auto w-full text-3xl" />
          <Link
            to="/games/$gameId"
            params={{ gameId: g.id }}
            className="truncate text-sm font-medium after:absolute after:inset-0 after:rounded-lg focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring focus-visible:after:ring-inset"
          >
            {gameName(g)}
          </Link>
          <span className="flex">
            <GameStatus game={g} />
          </span>
        </li>
      ))}
    </ul>
  );
}
