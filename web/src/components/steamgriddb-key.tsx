import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { SteamGridDbStatus } from "@/bindings/SteamGridDbStatus";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { Input, Label } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";

/** Enters a new key. The field is never filled from the server: the key does not come back. */
function KeyForm({ onSaved }: { onSaved: (status: SteamGridDbStatus) => void }) {
  const [key, setKey] = useState("");
  const save = useMutation({
    mutationFn: () => api.setSteamGridDbKey(key),
    onSuccess: (status) => {
      setKey("");
      onSaved(status);
    },
  });
  return (
    <form
      className="flex flex-wrap items-end gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <div className="flex min-w-72 flex-1 flex-col gap-1.5">
        <Label htmlFor="steamgriddb-key">{m.steamgriddb_key()}</Label>
        <Input
          id="steamgriddb-key"
          type="password"
          autoComplete="off"
          spellCheck={false}
          className="font-mono text-[13px]"
          value={key}
          onChange={(e) => setKey(e.target.value)}
          required
        />
      </div>
      <Button type="submit" disabled={save.isPending}>
        {m.steamgriddb_save()}
      </Button>
      {save.error && <p className="w-full text-[13px] text-destructive">{save.error.message}</p>}
    </form>
  );
}

/** The SteamGridDB key for covers Steam has none of: whether one is set, replace, remove. */
export function SteamGridDbKey() {
  const client = useQueryClient();
  const status = useQuery({ queryKey: ["steamgriddb"], queryFn: api.steamGridDb });
  const [replacing, setReplacing] = useState(false);
  const saved = (next: SteamGridDbStatus) => {
    client.setQueryData(["steamgriddb"], next);
    setReplacing(false);
    // Covers arrive in the background; the lists pick them up on their next refresh.
    return client.invalidateQueries({ queryKey: ["games"] });
  };
  const remove = useMutation({ mutationFn: api.removeSteamGridDbKey, onSuccess: saved });
  const s = status.data;

  return (
    <Card>
      <CardHeader>
        <div className="flex flex-col gap-0.5">
          <CardTitle>{m.steamgriddb_title()}</CardTitle>
          <CardDescription>
            {m.steamgriddb_text()} {m.steamgriddb_how()}
          </CardDescription>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-3 text-sm">
        {!s && <Skeleton className="h-10" />}
        {s && !s.enabled && <p className="text-muted-foreground">{m.steamgriddb_off()}</p>}
        {s?.rejected && (
          <p role="alert" className="text-destructive">
            {m.steamgriddb_rejected()}
          </p>
        )}
        {s?.key === "environment" && <p className="text-muted-foreground">{m.steamgriddb_env()}</p>}
        {s?.key === "saved" && !replacing && (
          <div className="flex flex-wrap items-center gap-2">
            <p className="flex-1 text-muted-foreground">{m.steamgriddb_saved()}</p>
            <Button size="sm" variant="outline" onClick={() => setReplacing(true)}>
              {m.steamgriddb_replace()}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => remove.mutate()} disabled={remove.isPending}>
              {m.steamgriddb_remove()}
            </Button>
          </div>
        )}
        {s && (s.key === "none" || replacing) && <KeyForm onSaved={saved} />}
        {remove.error && <p className="text-[13px] text-destructive">{remove.error.message}</p>}
      </CardContent>
    </Card>
  );
}
