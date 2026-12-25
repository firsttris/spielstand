import { useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
import type { CoverGameHit } from "@/bindings/CoverGameHit";
import { Button } from "@/components/ui/button";
import { ErrorNote } from "@/components/ui/error-note";
import { Input, Label } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { hitLabel } from "@/lib/cover";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";

/** The covers of one SteamGridDB game as thumbnails from this server; a click keeps one. */
function CoverOptions({
  hit,
  onChoose,
  busy,
}: {
  hit: CoverGameHit;
  onChoose: (grid: number) => void;
  busy: boolean;
}) {
  const options = useQuery({
    queryKey: ["coverOptions", hit.id],
    queryFn: () => api.coverOptions(hit.id),
    meta: { ownError: true },
  });
  if (options.error) return <ErrorNote error={options.error} />;
  if (!options.data) return <Skeleton className="h-40" />;
  if (options.data.length === 0)
    return <p className="text-sm text-muted-foreground">{m.cover_no_options()}</p>;
  return (
    // -m-1 p-1: the rings around the covers would be cut off where the list scrolls
    <ul
      className="-m-1 grid max-h-80 grid-cols-3 gap-2 overflow-y-auto p-1 sm:grid-cols-4"
      aria-label={hitLabel(hit)}
    >
      {options.data.map((option, i) => (
        <li key={option.id}>
          <button
            type="button"
            disabled={busy}
            onClick={() => onChoose(option.id)}
            aria-label={m.cover_option({ n: i + 1 })}
            className="block aspect-[2/3] w-full overflow-hidden rounded-md ring-1 ring-border hover:ring-2 hover:ring-primary focus-visible:ring-[3px] focus-visible:ring-ring focus-visible:outline-none disabled:opacity-50"
          >
            <img
              src={api.coverThumbUrl(option.id)}
              alt=""
              loading="lazy"
              className="size-full object-cover"
            />
          </button>
        </li>
      ))}
    </ul>
  );
}

/** Searches SteamGridDB through this server, starting with the game's own name. */
export function CoverPicker({ game, name, onChosen }: { game: string; name: string; onChosen: () => void }) {
  const [input, setInput] = useState(name);
  const [query, setQuery] = useState(name);
  const [picked, setPicked] = useState<CoverGameHit>();
  const hits = useQuery({
    queryKey: ["coverSearch", query],
    queryFn: () => api.coverSearch(query),
    meta: { ownError: true },
  });
  const choose = useMutation({
    mutationFn: (grid: number) => api.setCover(game, { kind: "grid", grid }),
    onSuccess: onChosen,
  });
  // With a single result there is nothing to pick.
  const shown = picked ?? (hits.data?.length === 1 ? hits.data[0] : undefined);

  return (
    <div className="flex flex-col gap-4">
      <form
        className="flex items-end gap-2"
        onSubmit={(e) => {
          e.preventDefault();
          setPicked(undefined);
          setQuery(input.trim());
        }}
      >
        <div className="flex flex-1 flex-col gap-1.5">
          <Label htmlFor="cover-search">{m.cover_search_label()}</Label>
          <Input id="cover-search" value={input} onChange={(e) => setInput(e.target.value)} required />
        </div>
        <Button type="submit" variant="outline">
          {m.cover_search()}
        </Button>
      </form>

      <ErrorNote error={hits.error} />
      {hits.isPending && <Skeleton className="h-10" />}
      {hits.data?.length === 0 && <p className="text-sm text-muted-foreground">{m.cover_no_games()}</p>}
      {hits.data && hits.data.length > 1 && (
        <div className="flex flex-col gap-1.5">
          <span className="text-[13px] text-muted-foreground">{m.cover_pick_game()}</span>
          <ul className="flex flex-wrap gap-1.5" aria-label={m.cover_pick_game()}>
            {hits.data.map((hit) => (
              <li key={hit.id}>
                <Button
                  size="sm"
                  variant="outline"
                  aria-pressed={shown?.id === hit.id}
                  className={cn(shown?.id === hit.id && "border-primary bg-accent")}
                  onClick={() => setPicked(hit)}
                >
                  {hitLabel(hit)}
                </Button>
              </li>
            ))}
          </ul>
        </div>
      )}
      {shown && <CoverOptions hit={shown} onChoose={(grid) => choose.mutate(grid)} busy={choose.isPending} />}
      <ErrorNote error={choose.error} />
    </div>
  );
}
