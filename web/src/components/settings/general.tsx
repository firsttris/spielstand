import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import type { SaveMode } from "@/bindings/SaveMode";
import { modeText } from "@/components/mode-label";
import { Button } from "@/components/ui/button";
import { Card, CardDescription, CardTitle } from "@/components/ui/card";
import { Skeleton } from "@/components/ui/misc";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";
import { getLocale, type Locale, locales, setLocale } from "@/paraglide/runtime";

const languageNames: Record<string, string> = { de: "Deutsch", en: "English" };

/** The mode for every game without its own. */
export function DefaultModeCard() {
  const client = useQueryClient();
  const settings = useQuery({ queryKey: ["settings"], queryFn: api.settings });
  const defaultMode = useMutation({
    mutationFn: (mode: SaveMode) => api.setDefaultMode(mode),
    onSuccess: (saved) => client.setQueryData(["settings"], saved),
  });
  return (
    <Card className="flex flex-wrap items-center gap-3 p-5">
      <div className="flex min-w-72 flex-1 flex-col gap-0.5">
        <CardTitle>{m.default_mode_title()}</CardTitle>
        <CardDescription>
          {m.default_mode_text()} {settings.data && modeText(settings.data.defaultMode)}
        </CardDescription>
      </div>
      {!settings.data ? (
        <Skeleton className="h-10 w-48" />
      ) : (
        <Select
          value={settings.data.defaultMode}
          onValueChange={(v) => defaultMode.mutate(v as SaveMode)}
          disabled={defaultMode.isPending}
        >
          <SelectTrigger className="w-48" aria-label={m.default_mode_title()}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="sync">{m.mode_sync()}</SelectItem>
            <SelectItem value="backup">{m.mode_backup()}</SelectItem>
          </SelectContent>
        </Select>
      )}
    </Card>
  );
}

/** Language, version and logout. */
export function LanguageCard() {
  const client = useQueryClient();
  const overview = useQuery({ queryKey: ["overview"], queryFn: api.overview });
  const logout = useMutation({
    mutationFn: api.logout,
    onSuccess: () => client.invalidateQueries({ queryKey: ["session"] }),
  });
  return (
    <Card className="flex flex-wrap items-center gap-3 p-5">
      <div className="flex min-w-60 flex-1 flex-col gap-0.5">
        <CardTitle>{m.language()}</CardTitle>
        <CardDescription>
          {m.version_text({ version: overview.data?.version ?? "" })} ·{" "}
          <a className="underline underline-offset-2" href="https://github.com/firsttris/spielstand">
            {/* i18n-ignore: names */}
            Spielstand by Tristan Teufel
          </a>
        </CardDescription>
      </div>
      <Select value={getLocale()} onValueChange={(v) => setLocale(v as Locale)}>
        <SelectTrigger className="w-40" aria-label={m.language()}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {locales.map((l) => (
            <SelectItem key={l} value={l}>
              {languageNames[l] ?? l}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <Button variant="outline" onClick={() => logout.mutate()}>
        {m.logout()}
      </Button>
    </Card>
  );
}
