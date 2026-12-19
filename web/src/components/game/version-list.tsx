import { ClockIcon, MonitorIcon } from "lucide-react";
import type { VersionRow } from "@/bindings/VersionRow";
import { Badge } from "@/components/ui/badge";
import { Card, CardDescription, CardTitle } from "@/components/ui/card";
import { bytes, dateTime, duration } from "@/lib/format";
import { type Edge, layout, type Placed } from "@/lib/timeline";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";
import { versionReason } from "./version-label";

const ROW = 64;
const LANE = 22;
const x = (lane: number) => 10 + lane * LANE;
const y = (row: number) => row * ROW + ROW / 2;

type Node = Placed<VersionRow & { id: string; parent: string | null; createdAt: string }>;

/** Open branches (a conflict) are drawn in the warning colour, the current state's line in the
 * accent, everything else neutral. */
function tone(node: Node): "head" | "branch" | "other" {
  if (node.mainline) return "head";
  return node.version.isBranch ? "branch" : "other";
}

const stroke = { head: "stroke-primary", branch: "stroke-warning", other: "stroke-border-strong" };

function edgePath({ from, to }: Edge): string {
  const [x1, y1, x2, y2] = [x(from.lane), y(from.row), x(to.lane), y(to.row)];
  if (x1 === x2) return `M${x1} ${y1}V${y2}`;
  const bend = y2 - ROW * 0.75;
  return `M${x1} ${y1}V${bend}C${x1} ${bend + ROW * 0.4} ${x2} ${y2 - ROW * 0.4} ${x2} ${y2}`;
}

function Graph({ nodes, edges, lanes }: { nodes: Node[]; edges: Edge[]; lanes: number }) {
  const byRow = new Map(nodes.map((n) => [n.row, n]));
  return (
    <svg
      aria-hidden="true"
      className="pointer-events-none absolute top-0 left-0"
      width={x(lanes - 1) + 10}
      height={nodes.length * ROW}
    >
      {edges.map((e) => {
        const child = byRow.get(e.from.row);
        return (
          <path
            key={`${e.from.row}-${e.to.row}`}
            d={edgePath(e)}
            className={cn("fill-none", child ? stroke[tone(child)] : "stroke-border-strong")}
            strokeWidth={2}
          />
        );
      })}
      {nodes.map((n) => (
        <g key={n.version.id}>
          {n.forkPoint && (
            <circle
              cx={x(n.lane)}
              cy={y(n.row)}
              r={8}
              className="fill-none stroke-primary"
              strokeWidth={1.5}
            />
          )}
          <circle
            cx={x(n.lane)}
            cy={y(n.row)}
            r={n.version.isHead ? 5.5 : 4.5}
            className={cn(
              n.version.isHead ? "fill-primary" : n.version.isBranch ? "fill-warning" : "fill-card",
              stroke[tone(n)],
            )}
            strokeWidth={2}
          />
        </g>
      ))}
    </svg>
  );
}

function Row({
  node,
  selected,
  indent,
  onSelect,
}: {
  node: Node;
  selected: boolean;
  indent: number;
  onSelect: () => void;
}) {
  const row = node.version;
  const played = row.meta.trigger === "session" && row.meta.sessionSeconds;
  return (
    <li style={{ height: ROW }} className="py-1">
      <button
        type="button"
        aria-pressed={selected}
        onClick={onSelect}
        style={{ paddingLeft: indent }}
        className={cn(
          "flex h-full w-full items-center gap-3 rounded-lg border pr-3 text-left text-sm focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring/50",
          selected ? "border-border-strong bg-accent" : "border-transparent hover:bg-accent/60",
        )}
      >
        <span className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="flex min-w-0 items-center gap-2 overflow-hidden whitespace-nowrap">
            <span className="font-medium">{dateTime(row.meta.createdAt)}</span>
            {row.isHead && (
              <Badge variant="info" className="h-5 shrink-0 px-1.5 text-[11px]">
                {m.badge_head()}
              </Badge>
            )}
            {row.isBranch && (
              <Badge variant="warning" className="h-5 shrink-0 px-1.5 text-[11px]">
                {m.badge_branch()}
              </Badge>
            )}
            {node.forkPoint && (
              <Badge variant="outline" className="h-5 shrink-0 px-1.5 text-[11px]">
                {m.timeline_ancestor()}
              </Badge>
            )}
            {row.onDevices.map((d) => (
              <Badge key={d} variant="outline" className="h-5 shrink-0 px-1.5 text-[11px]">
                {m.on_devices({ devices: d })}
              </Badge>
            ))}
            {row.pinned && (
              <Badge variant="outline" className="h-5 shrink-0 px-1.5 text-[11px]">
                {m.badge_pinned()}
              </Badge>
            )}
          </span>
          <span className="flex min-w-0 items-center gap-1.5 overflow-hidden text-xs whitespace-nowrap text-muted-foreground">
            <span className="flex shrink-0 items-center gap-1 font-medium text-foreground">
              <MonitorIcon className="size-3 text-muted-foreground" /> {row.deviceName}
            </span>
            <span aria-hidden="true">·</span>
            {played ? (
              <span className="flex shrink-0 items-center gap-1 text-subtle-foreground">
                <ClockIcon className="size-3" /> {m.timeline_played({ duration: duration(played) })}
              </span>
            ) : null}
            <span className="truncate">
              {played ? "· " : ""}
              {row.label ? `${row.label} · ` : ""}
              {versionReason(row)}
            </span>
          </span>
        </span>
        <span className="hidden shrink-0 font-mono text-xs text-muted-foreground sm:inline">
          {bytes(row.meta.blobSize)}
        </span>
      </button>
    </li>
  );
}

/** The versions as a graph: one lane per line of descent, a conflict as a fork from the common
 * ancestor, the current state's line straight on the left. */
export function VersionList({
  versions,
  selected,
  onSelect,
}: {
  versions: VersionRow[];
  selected: string | undefined;
  onSelect: (id: string) => void;
}) {
  const { nodes, edges, lanes } = layout(
    versions.map((v) => ({ ...v, id: v.meta.id, parent: v.meta.parent, createdAt: v.meta.createdAt })),
  );
  const indent = x(lanes - 1) + 22;
  return (
    <Card className="flex min-w-0 flex-[1_1_400px] flex-col gap-3 p-5">
      <div className="flex flex-col gap-0.5">
        <CardTitle>{m.versions_title()}</CardTitle>
        <CardDescription>{m.versions_text()}</CardDescription>
      </div>
      <div className="relative">
        <Graph nodes={nodes} edges={edges} lanes={lanes} />
        <ol className="flex flex-col" aria-label={m.versions_title()}>
          {nodes.map((n) => (
            <Row
              key={n.version.id}
              node={n}
              indent={indent}
              selected={n.version.id === selected}
              onSelect={() => onSelect(n.version.id)}
            />
          ))}
        </ol>
      </div>
    </Card>
  );
}
