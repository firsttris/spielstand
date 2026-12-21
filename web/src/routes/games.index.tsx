import { useQuery } from "@tanstack/react-query";
import { createFileRoute } from "@tanstack/react-router";
import { useState } from "react";
import { GameTable } from "@/components/game-table";
import { Card, CardContent } from "@/components/ui/card";
import { Input, Label } from "@/components/ui/input";
import { PageHeader, Skeleton } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { gameName } from "@/lib/game-name";
import { m } from "@/paraglide/messages";

export const Route = createFileRoute("/games/")({ component: Games });

function Games() {
  const games = useQuery({ queryKey: ["games"], queryFn: api.games, refetchInterval: 5_000 });
  const [query, setQuery] = useState("");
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
      </PageHeader>
      <Card>
        <CardContent className="px-3 pt-3">
          {!games.data ? (
            <Skeleton className="h-64" />
          ) : shown.length === 0 && games.data.length > 0 ? (
            <p className="px-3 py-6 text-center text-sm text-muted-foreground">
              {m.games_no_match({ query: query.trim() })}
            </p>
          ) : (
            <GameTable games={shown} />
          )}
        </CardContent>
      </Card>
    </>
  );
}
