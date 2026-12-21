import { ArrowDownIcon, ArrowUpDownIcon, ArrowUpIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select";
import { firstDir, type GameSort, isSortKey, type SortKey, sortKeys } from "@/lib/game-sort";
import { m } from "@/paraglide/messages";

/** The columns' names; the grid's choice uses the same, so both say the same order. */
export const sortLabels: Record<SortKey, () => string> = {
  name: m.col_game,
  device: m.col_last_device,
  played: m.col_last_version,
  status: m.col_status,
};

const DirIcon = ({ dir }: { dir: GameSort["dir"] }) =>
  dir === "asc" ? <ArrowUpIcon aria-hidden /> : <ArrowDownIcon aria-hidden />;

/** A column head of the games table that sorts by its column; `aria-sort` says how. */
export function SortHeader({
  column,
  sort,
  onSort,
  className,
}: {
  column: SortKey;
  sort: GameSort;
  onSort: (key: SortKey) => void;
  className: string;
}) {
  const active = sort.key === column;
  return (
    <th className={className} aria-sort={active ? (sort.dir === "asc" ? "ascending" : "descending") : "none"}>
      <button
        type="button"
        className="-mx-1 inline-flex items-center gap-1 rounded px-1 hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring [&_svg]:size-3.5"
        onClick={() => onSort(column)}
      >
        {sortLabels[column]()}
        {active ? <DirIcon dir={sort.dir} /> : <ArrowUpDownIcon aria-hidden className="opacity-40" />}
      </button>
    </th>
  );
}

/** The order for the grid, which has no column heads: a column to sort by and its direction. */
export function GridSort({ sort, onChange }: { sort: GameSort; onChange: (sort: GameSort) => void }) {
  const reverse = sort.dir === "asc" ? "desc" : "asc";
  const label = reverse === "asc" ? m.games_sort_ascending() : m.games_sort_descending();
  return (
    <div className="flex items-center gap-1">
      <Select
        value={sort.key}
        onValueChange={(key) => isSortKey(key) && onChange({ key, dir: firstDir(key) })}
      >
        <SelectTrigger className="w-48" aria-label={m.games_sort()}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {sortKeys.map((key) => (
            <SelectItem key={key} value={key}>
              {sortLabels[key]()}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
      <Button
        variant="outline"
        size="icon"
        aria-label={label}
        title={label}
        onClick={() => onChange({ key: sort.key, dir: reverse })}
      >
        <DirIcon dir={sort.dir} />
      </Button>
    </div>
  );
}
