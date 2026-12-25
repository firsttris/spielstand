import { useRef } from "react";
import type { GameDetail } from "@/bindings/GameDetail";
import type { VersionRow } from "@/bindings/VersionRow";
import type { Target } from "./load-version";
import { VersionList } from "./version-list";
import { VersionPanel } from "./version-panel";

/** Brings the panel into view. Below the list a click on a row leads to it, the keyboard too. Next to
 * the list it stays in view on its own, except at the list's end: there it ends with the list, and a
 * high one begins above the window. */
function leadTo(panel: HTMLElement | null) {
  const list = panel?.previousElementSibling;
  if (!panel || !list) return;
  const { top } = panel.getBoundingClientRect();
  const below = top > list.getBoundingClientRect().bottom;
  if (!below && top >= 0) return;
  if (below) panel.focus({ preventScroll: true });
  const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  panel.scrollIntoView({ block: "start", behavior: still ? "auto" : "smooth" });
}

/** The versions and, next to them or below, the one chosen. */
export function Versions({
  game,
  shown,
  onShow,
  target,
  onStateChanged,
}: {
  game: GameDetail;
  shown: VersionRow | undefined;
  onShow: (id: string) => void;
  target: Target;
  onStateChanged: () => void;
}) {
  const panel = useRef<HTMLElement>(null);
  return (
    <div className="@container">
      <div className="flex flex-wrap items-start gap-5">
        <VersionList
          versions={game.versions}
          openBranches={game.openBranches}
          selected={shown?.meta.id}
          onSelect={(id) => {
            onShow(id);
            leadTo(panel.current);
          }}
        />
        {shown && (
          // From 780px on (400 + 20 + 360) both fit next to each other.
          <section
            ref={panel}
            tabIndex={-1}
            aria-labelledby="selected-version"
            className="min-w-0 flex-[1_1_360px] scroll-mt-4 rounded-xl focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring @min-[780px]:sticky @min-[780px]:top-6"
          >
            <VersionPanel
              key={shown.meta.id}
              game={game}
              row={shown}
              target={target}
              onStateChanged={onStateChanged}
            />
          </section>
        )}
      </div>
    </div>
  );
}
