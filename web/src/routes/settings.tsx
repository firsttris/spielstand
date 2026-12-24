import { createFileRoute } from "@tanstack/react-router";
import { CustomGames } from "@/components/custom-games";
import { ImportCard, MirrorCard } from "@/components/settings/data";
import { DefaultModeCard } from "@/components/settings/general";
import { NotificationsCard } from "@/components/settings/notifications";
import { PasswordCard } from "@/components/settings/password";
import { SteamGridDbKey } from "@/components/steamgriddb-key";
import { PageHeader } from "@/components/ui/misc";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { m } from "@/paraglide/messages";

const tabs = ["general", "games", "data"] as const;
export type SettingsTab = (typeof tabs)[number];

/** The open tab lives in the address, so a link can open it and a reload keeps it. */
const validateSearch = (search: Record<string, unknown>): { tab?: SettingsTab } =>
  tabs.includes(search.tab as SettingsTab) && search.tab !== "general"
    ? { tab: search.tab as SettingsTab }
    : {};

export const Route = createFileRoute("/settings")({ component: Settings, validateSearch });

const labels: Record<SettingsTab, () => string> = {
  general: m.settings_tab_general,
  games: m.settings_tab_games,
  data: m.settings_tab_data,
};

// The panels stay mounted, so a look at another tab keeps what was typed and a running import's result.
function Settings() {
  const tab = Route.useSearch().tab ?? "general";
  const navigate = Route.useNavigate();
  return (
    <>
      <PageHeader title={m.nav_settings()} />
      <Tabs
        value={tab}
        onValueChange={(next) =>
          navigate({ search: next === "general" ? {} : { tab: next as SettingsTab }, replace: true })
        }
        className="flex flex-col gap-6"
      >
        <TabsList aria-label={m.settings_tabs()}>
          {tabs.map((t) => (
            <TabsTrigger key={t} value={t}>
              {labels[t]()}
            </TabsTrigger>
          ))}
        </TabsList>
        <TabsContent forceMount value="general">
          <DefaultModeCard />
          <NotificationsCard />
          <PasswordCard />
        </TabsContent>
        <TabsContent forceMount value="games">
          <CustomGames />
          <SteamGridDbKey />
        </TabsContent>
        <TabsContent forceMount value="data">
          <ImportCard />
          <MirrorCard />
        </TabsContent>
      </Tabs>
    </>
  );
}
