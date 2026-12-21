import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import { GameGrid } from "@/components/game-grid";
import { GameTable } from "@/components/game-table";
import { Card, CardContent } from "@/components/ui/card";
import { Input, Label } from "@/components/ui/input";
import { PageHeader, Skeleton } from "@/components/ui/misc";
import { type GamesView, rememberedView, rememberView, ViewToggle } from "@/components/view-toggle";
import { api } from "@/lib/api";
import { gameName } from "@/lib/game-name";
import { m } from "@/paraglide/messages";

/** The chosen view lives in the address, so it survives a reload and a link keeps it. */
const validateSearch = (search: Record<string, unknown>): { view?: GamesView } =>
  search.view === "grid" || search.view === "list" ? { view: search.view } : {};

export const Route = createFileRoute("/games/")({ component: Games, validateSearch });

function Games() {
  const games = useQuery({ queryKey: ["games"], queryFn: api.games, refetchInterval: 5_000 });
  const [query, setQuery] = useState("");
  const chosen = Route.useSearch().view;
  const view = chosen ?? rememberedView();
  useEffect(() => {
    if (chosen) rememberView(chosen);
  }, [chosen]);
  const navigate = Route.useNavigate();
  const shown = (games.data ?? [])
    .filter((g) => gameName(g).toLowerCase().includes(query.trim().toLowerCase()))
    .sort((a, b) => Number(b.conflict) - Number(a.conflict) || gameName(a).localeCompare(gameName(b)));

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
        <ViewToggle value={view} onChange={(next) => navigate({ search: { view: next }, replace: true })} />
      </PageHeader>
      <Card>
        <CardContent className="px-3 pt-3">
          {!games.data ? (
            <Skeleton className="h-64" />
          ) : shown.length === 0 && games.data.length > 0 ? (
            <p className="px-3 py-6 text-center text-sm text-muted-foreground">
              {m.games_no_match({ query: query.trim() })}
            </p>
          ) : view === "grid" ? (
            <GameGrid games={shown} />
          ) : (
            <GameTable games={shown} />
          )}
        </CardContent>
      </Card>
    </>
  );
}
