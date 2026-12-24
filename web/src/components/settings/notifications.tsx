import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { NotifyKind } from "@/bindings/NotifyKind";
import type { NotifyStatus } from "@/bindings/NotifyStatus";
import { Button } from "@/components/ui/button";
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card";
import { ErrorNote } from "@/components/ui/error-note";
import { Input, Label } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/misc";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";
import { getLocale } from "@/paraglide/runtime";

const names: Record<NotifyKind, string> = { ntfy: "ntfy", webhook: "Webhook" };
const examples: Record<NotifyKind, string> = {
  ntfy: "https://ntfy.sh/…",
  webhook: "https://…",
};

/** Enters where messages go. The address is a secret like a key: it does not come back. */
function TargetForm({ onSaved }: { onSaved: (status: NotifyStatus) => void }) {
  const [kind, setKind] = useState<NotifyKind>("ntfy");
  const [url, setUrl] = useState("");
  const save = useMutation({
    mutationFn: () => api.setNotify({ kind, url, language: getLocale() }),
    onSuccess: onSaved,
  });
  return (
    <form
      className="flex flex-wrap items-end gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        save.mutate();
      }}
    >
      <Select value={kind} onValueChange={(v) => setKind(v as NotifyKind)}>
        <SelectTrigger className="w-32" aria-label={m.notify_kind()}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="ntfy">{names.ntfy}</SelectItem>
          <SelectItem value="webhook">{names.webhook}</SelectItem>
        </SelectContent>
      </Select>
      <div className="flex min-w-60 flex-1 flex-col gap-1.5">
        <Label htmlFor="notify-url">{m.notify_address()}</Label>
        <Input
          id="notify-url"
          type="url"
          autoComplete="off"
          spellCheck={false}
          className="font-mono text-[13px]"
          placeholder={examples[kind]}
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          required
        />
      </div>
      <Button type="submit" disabled={save.isPending}>
        {m.notify_save()}
      </Button>
      <ErrorNote error={save.error} className="w-full" />
    </form>
  );
}

/** Messages when something needs the person while no page is open: set up, replace, turn off. */
export function NotificationsCard() {
  const client = useQueryClient();
  const status = useQuery({ queryKey: ["notify"], queryFn: api.notify });
  const [replacing, setReplacing] = useState(false);
  const saved = (next: NotifyStatus) => {
    client.setQueryData(["notify"], next);
    setReplacing(false);
  };
  const remove = useMutation({ mutationFn: api.removeNotify, onSuccess: saved });
  const s = status.data;
  return (
    <Card>
      <CardHeader>
        <div className="flex flex-col gap-0.5">
          <CardTitle>{m.notify_title()}</CardTitle>
          <CardDescription>
            {m.notify_text()} {m.notify_how()}
          </CardDescription>
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-3 text-sm">
        {!s && <Skeleton className="h-10" />}
        {s?.kind && !replacing && (
          <div className="flex flex-wrap items-center gap-2">
            <p role="status" className="flex-1 text-muted-foreground">
              {m.notify_on({ kind: names[s.kind], host: s.host ?? "" })}
            </p>
            <Button size="sm" variant="outline" onClick={() => setReplacing(true)}>
              {m.notify_replace()}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => remove.mutate()} disabled={remove.isPending}>
              {m.notify_off()}
            </Button>
          </div>
        )}
        {s?.lastError && (
          <p role="alert" className="text-destructive">
            {m.notify_last_error({ error: s.lastError })}
          </p>
        )}
        {s && (!s.kind || replacing) && <TargetForm onSaved={saved} />}
        <ErrorNote error={remove.error} />
      </CardContent>
    </Card>
  );
}
