import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import {
  ActivityIcon,
  Gamepad2Icon,
  LayoutDashboardIcon,
  type LucideIcon,
  MonitorIcon,
  SettingsIcon,
  ShieldCheckIcon,
} from "lucide-react";
import { useEffect } from "react";
import { Switches } from "@/components/app-switches";
import { ServerTrouble } from "@/components/server-trouble";
import { ErrorNote } from "@/components/ui/error-note";
import { Dot } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { followChanges, live } from "@/lib/live";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";

const RELEASES = "https://github.com/firsttris/spielstand/releases";

/** The app's mark: the shield on the brand colour, the same in both themes. */
export function Brand({ size = "md" }: { size?: "md" | "lg" }) {
  return (
    <span className="flex items-center gap-2.5 text-strong">
      <span
        className={cn(
          "flex items-center justify-center rounded-lg bg-brand text-on-brand",
          size === "lg" ? "size-8" : "size-[30px]",
        )}
      >
        <ShieldCheckIcon className="size-[18px]" aria-hidden="true" />
      </span>
      {/* i18n-ignore: the product's name */}
      <span className={cn("font-bold tracking-[-0.02em]", size === "lg" ? "text-[22px]" : "text-[19px]")}>
        Spielstand
      </span>
    </span>
  );
}

type NavItem = { to: string; label: () => string; Icon: LucideIcon; exact?: boolean; count?: number };

// From lg on a column at the left; below it the same entries in rows under the bar, on a phone a
// grid of icons with their names under them (as in haul and namarr). What is needed rarely (language,
// theme, the server's state) stands below the content there, so the page starts further up.
const navLink =
  "relative flex min-h-[52px] flex-col items-center justify-center gap-[3px] rounded-md py-1.5 text-center text-[11px] leading-tight font-medium tracking-tight text-muted-foreground hover:bg-hover hover:text-strong sm:h-10 sm:min-h-0 sm:flex-row sm:gap-3 sm:px-3 sm:py-0 sm:text-left sm:text-sm sm:tracking-normal [&.active]:bg-active [&.active]:text-strong";

function NavLinks({ items }: { items: NavItem[] }) {
  return (
    <nav
      aria-label={m.nav_label()}
      className="grid basis-full grid-cols-5 gap-0.5 sm:flex sm:flex-wrap sm:gap-0.5 lg:basis-auto lg:flex-col lg:flex-nowrap"
    >
      {items.map(({ to, label, Icon, exact, count }) => (
        <Link key={to} to={to} className={navLink} activeOptions={{ exact }}>
          <Icon className="size-4 shrink-0" aria-hidden="true" />
          <span className="max-w-full hyphens-auto sm:flex-grow">{label()}</span>
          {count !== undefined && (
            <span className="absolute top-1 right-[calc(50%-26px)] font-mono text-[11px] text-dim sm:static sm:text-xs">
              {count}
            </span>
          )}
        </Link>
      ))}
    </nav>
  );
}

/** The box in the sidebar's foot: how the server is, where it is, which version, and logging out. */
function StatusBox() {
  const client = useQueryClient();
  const overview = useQuery({ queryKey: ["overview"], queryFn: api.overview, ...live(10_000) });
  const logout = useMutation({
    mutationFn: api.logout,
    onSuccess: () => client.invalidateQueries({ queryKey: ["session"] }),
  });
  const o = overview.data;
  const mirrorOk = o && (!o.mirror.enabled || (!o.mirror.lastError && o.mirror.pending === 0));

  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 lg:flex-col lg:items-stretch lg:gap-1.5 lg:rounded-[10px] lg:border lg:border-line-2 lg:bg-card lg:p-4">
      {o && (
        <>
          <span className="flex items-center gap-2 text-[13px] font-medium" role="status">
            <Dot className={cn(mirrorOk ? "bg-success" : "bg-warning")} /> {m.nav_server_status()}
          </span>
          <span className="text-xs text-muted-foreground">
            {m.nav_agents_online({ online: o.devicesOnline, total: o.devices })}
            {o.mirror.enabled &&
              ` · ${o.mirror.pending === 0 ? m.mirror_current() : m.mirror_pending({ n: o.mirror.pending })}`}
          </span>
        </>
      )}
      <span className="hidden font-mono text-xs text-dim lg:block">{window.location.host}</span>
      {o && (
        <a
          href={`${RELEASES}/tag/v${o.version}`}
          target="_blank"
          rel="noreferrer"
          title={m.nav_release_notes()}
          className="inline-flex min-h-6 items-center self-start font-mono text-xs text-dim hover:text-strong pointer-coarse:min-h-11"
        >
          {m.nav_version({ version: o.version })}
        </a>
      )}
      <button
        type="button"
        onClick={() => logout.mutate()}
        className="inline-flex min-h-6 cursor-pointer items-center self-start text-xs text-link hover:text-link-hover pointer-coarse:min-h-11"
      >
        {m.logout()}
      </button>
      <ErrorNote error={logout.error} className="text-xs" />
    </div>
  );
}

/** The page around every view but the login: the sidebar (a bar on small screens) and the content. */
export function AppShell({ children }: { children: React.ReactNode }) {
  const client = useQueryClient();
  useEffect(() => followChanges(client), [client]);
  const overview = useQuery({ queryKey: ["overview"], queryFn: api.overview, ...live(10_000) });
  const o = overview.data;
  const items: NavItem[] = [
    { to: "/", label: m.nav_overview, Icon: LayoutDashboardIcon, exact: true },
    { to: "/games", label: m.nav_games, Icon: Gamepad2Icon, count: o?.games },
    { to: "/devices", label: m.nav_devices, Icon: MonitorIcon, count: o?.devices },
    { to: "/activity", label: m.nav_activity, Icon: ActivityIcon },
    { to: "/settings", label: m.nav_settings, Icon: SettingsIcon },
  ];

  return (
    <div className="flex min-h-dvh flex-col lg:flex-row">
      <a
        href="#main"
        className="sr-only z-50 rounded-md bg-primary px-4 py-2 font-semibold text-primary-foreground focus:not-sr-only focus:fixed focus:top-2 focus:left-2"
      >
        {m.nav_skip()}
      </a>
      {/* The column keeps the sidebar's colour down the whole page; its content stays in view */}
      <aside className="border-b border-line-2 bg-sidebar lg:w-[232px] lg:shrink-0 lg:border-r lg:border-b-0">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-2 pt-2 pb-1 sm:gap-3 sm:px-4 sm:py-3 lg:sticky lg:top-0 lg:h-dvh lg:flex-col lg:flex-nowrap lg:items-stretch lg:gap-7 lg:overflow-y-auto lg:px-4 lg:py-6">
          <Link to="/" className="px-2">
            <Brand />
          </Link>
          <Switches className="ml-auto hidden sm:flex lg:hidden" />
          <NavLinks items={items} />
          <div className="hidden basis-full flex-col gap-3 sm:flex lg:mt-auto lg:basis-auto">
            <Switches className="hidden lg:flex" />
            <StatusBox />
          </div>
        </div>
      </aside>
      <main id="main" tabIndex={-1} className="min-w-0 flex-1 px-4 py-6 outline-none sm:px-8">
        <div className="mx-auto flex w-full max-w-[1600px] flex-col gap-6">
          <ServerTrouble />
          {children}
        </div>
      </main>
      <footer className="flex flex-col gap-3 border-t border-line-2 bg-sidebar px-4 py-4 sm:hidden">
        <Switches />
        <StatusBox />
      </footer>
    </div>
  );
}
