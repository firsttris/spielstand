import type { ConflictView } from "@/bindings/ConflictView";
import type { VersionRow } from "@/bindings/VersionRow";
import { Badge } from "@/components/ui/badge";
import { type Cell, cell } from "@/lib/conflict";
import { shortPaths } from "@/lib/diff";
import { bytes } from "@/lib/format";
import { m } from "@/paraglide/messages";

const cellBadge: Record<Cell, { variant: "default" | "info" | "warning" | "success"; text: () => string }> = {
  changed: { variant: "info", text: m.cell_changed },
  added: { variant: "success", text: m.cell_added },
  removed: { variant: "warning", text: m.cell_removed },
  unchanged: { variant: "default", text: m.cell_unchanged },
  absent: { variant: "default", text: m.cell_absent },
  present: { variant: "info", text: m.cell_present },
  missing: { variant: "warning", text: m.cell_missing },
};

/** Each file that differs, with what every side did to it since the common ancestor. On a phone the
 * file has a line of its own above its sides: next to them, the last side was cut off. */
export function ConflictFiles({ view, sides }: { view: ConflictView; sides: VersionRow[] }) {
  if (view.files.length === 0) return null;
  const short = shortPaths(view.files.map((f) => f.path));
  return (
    <div className="flex flex-col gap-2">
      <h3 className="text-sm font-medium">{m.conflict_files_title()}</h3>
      <div className="overflow-x-auto rounded-lg border">
        <table className="w-full text-[13px] max-sm:block">
          <thead className="text-left text-xs text-muted-foreground max-sm:block">
            <tr className="border-b max-sm:flex">
              <th className="px-3 py-2 font-medium max-sm:hidden">{m.conflict_file()}</th>
              {sides.map((s) => (
                <th key={s.meta.id} className="px-3 py-2 font-medium max-sm:min-w-0 max-sm:flex-1">
                  {s.deviceName}
                </th>
              ))}
            </tr>
          </thead>
          <tbody className="max-sm:block">
            {view.files.map((f) => (
              <tr
                key={f.path}
                className="border-b border-border/50 last:border-0 max-sm:flex max-sm:flex-wrap"
              >
                <td className="px-3 py-2 align-top max-sm:basis-full max-sm:pb-0" title={f.path}>
                  <div className="flex flex-col gap-1">
                    <span className="font-mono text-xs break-all">{short.get(f.path) ?? f.path}</span>
                    {f.clash && (
                      <Badge variant="warning" className="h-5 w-fit px-1.5 text-[11px]">
                        {m.conflict_clash()}
                      </Badge>
                    )}
                    {f.sidesAgree && (
                      <span className="text-xs text-muted-foreground">{m.conflict_agree()}</span>
                    )}
                  </div>
                </td>
                {f.sides.map((side, i) => {
                  const c = cell(side);
                  return (
                    <td
                      key={sides[i]?.meta.id ?? i}
                      className="px-3 py-2 align-top max-sm:min-w-0 max-sm:flex-1"
                    >
                      <span className="flex flex-wrap items-center gap-1.5">
                        <Badge variant={cellBadge[c].variant} className="h-5 px-1.5 text-[11px]">
                          {cellBadge[c].text()}
                        </Badge>
                        {side.size !== null && (
                          <span className="text-xs text-muted-foreground">{bytes(side.size)}</span>
                        )}
                      </span>
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
