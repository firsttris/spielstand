import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { GameGrid } from "@/components/game-grid";
import { GridSort } from "@/components/game-sort";
import { GameTable } from "@/components/game-table";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import { Input, Label } from "@/components/ui/input";
import { PageHeader, Skeleton } from "@/components/ui/misc";
import { type GamesView, rememberedView, rememberView, ViewToggle } from "@/components/view-toggle";
import { api } from "@/lib/api";
import { gameName } from "@/lib/game-name";
import {
  type GameSort,
  nextSort,
  rememberedSort,
  rememberSort,
  type SortDir,
  type SortKey,
  sortFromSearch,
  sortGames,
} from "@/lib/game-sort";
import { live } from "@/lib/live";
import { listed } from "@/lib/needs";
import { m } from "@/paraglide/messages";

type GamesSearch = { view?: GamesView; sort?: SortKey; dir?: SortDir };

/** The chosen view and order live in the address, so they survive a reload and a link keeps them. */
const validateSearch = (search: Record<string, unknown>): GamesSearch => {
  const sort = sortFromSearch(search);
  return {
    ...(search.view === "grid" || search.view === "list" ? { view: search.view } : {}),
    ...(sort ? { sort: sort.key, dir: sort.dir } : {}),
  };
};

/** The view and the order from the address, else the last chosen ones, which the address then keeps. */
function useGamesSearch() {
  const search = Route.useSearch();
  const navigate = Route.useNavigate();
  const view = search.view ?? rememberedView();
  const sort = sortFromSearch(search) ?? rememberedSort();
  useEffect(() => {
    if (search.view) rememberView(search.view);
  }, [search.view]);
  useEffect(() => {
    if (search.sort && search.dir) rememberSort({ key: search.sort, dir: search.dir });
  }, [search.sort, search.dir]);
  const change = (next: GamesSearch) => navigate({ search: (prev) => ({ ...prev, ...next }), replace: true });
  return {
    view,
    sort,
    setView: (next: GamesView) => change({ view: next }),
    setSort: (next: GameSort) => change({ sort: next.key, dir: next.dir }),
  };
}

export const Route = createFileRoute("/games/")({ component: Games, validateSearch });

function Games() {
  const games = useQuery({ queryKey: ["games"], queryFn: api.games, ...live() });
  const [query, setQuery] = useState("");
  const { view, sort, setView, setSort } = useGamesSearch();
  const [withHidden, setWithHidden] = useState(false);
  const all = games.data ?? [];
  const hidden = all.length - listed(all).length;
  const shown = sortGames(
    (withHidden ? all : listed(all)).filter((g) =>
      gameName(g).toLowerCase().includes(query.trim().toLowerCase()),
    ),
    sort,
  );

  return (
    <>
      <PageHeader title={m.nav_games()} description={m.games_subtitle()}>
        <Label htmlFor="search" className="sr-only">
          {m.search_label()}
        </Label>
        <Input
          id="search"
          type="search"
          className="w-60"
          placeholder={m.search_placeholder()}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        {view === "grid" && <GridSort sort={sort} onChange={setSort} />}
        <ViewToggle value={view} onChange={setView} />
      </PageHeader>
      <Card>
        <CardContent className="px-3 pt-3">
          {!games.data ? (
            <Skeleton className="h-64" />
          ) : shown.length === 0 && query.trim() ? (
            <p className="px-3 py-6 text-center text-sm text-muted-foreground">
              {m.games_no_match({ query: query.trim() })}
            </p>
          ) : view === "grid" ? (
            <GameGrid games={shown} />
          ) : (
            <GameTable games={shown} sorting={{ sort, onSort: (key) => setSort(nextSort(sort, key)) }} />
          )}
        </CardContent>
      </Card>
      {hidden > 0 && (
        <Button
          variant="ghost"
          size="sm"
          className="self-start text-muted-foreground"
          onClick={() => setWithHidden(!withHidden)}
        >
          {withHidden ? m.hidden_hide({ n: hidden }) : m.hidden_show({ n: hidden })}
        </Button>
      )}
    </>
  );
}
