import { LayoutGridIcon, ListIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { m } from "@/paraglide/messages";

export type GamesView = "list" | "grid";

const views = [
  { view: "list", icon: ListIcon, label: m.games_view_list },
  { view: "grid", icon: LayoutGridIcon, label: m.games_view_grid },
] as const;

const storageKey = "spielstand.games-view";

/** The last chosen view, so links to the games without one (sidebar, breadcrumb) keep it. */
export const rememberedView = (): GamesView => {
  try {
    return localStorage.getItem(storageKey) === "grid" ? "grid" : "list";
  } catch {
    return "list"; // storage access can be denied
  }
};

export const rememberView = (view: GamesView): void => {
  try {
    localStorage.setItem(storageKey, view);
  } catch {
    // Without storage the view is only kept in the address.
  }
};

/** Switches the games page between the table and the cover grid. */
export function ViewToggle({ value, onChange }: { value: GamesView; onChange: (view: GamesView) => void }) {
  return (
    <fieldset aria-label={m.games_view()} className="m-0 flex min-w-0 rounded-md border border-input p-0.5">
      {views.map(({ view, icon: Icon, label }) => (
        <Button
          key={view}
          variant={value === view ? "secondary" : "ghost"}
          size="sm"
          className="h-8 px-2.5"
          aria-pressed={value === view}
          title={label()}
          onClick={() => onChange(view)}
        >
          <Icon />
          <span className="sr-only">{label()}</span>
        </Button>
      ))}
    </fieldset>
  );
}
