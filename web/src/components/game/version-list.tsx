import { ClockIcon, MonitorIcon } from "lucide-react";
import type { VersionRow } from "@/bindings/VersionRow";
import { Badge } from "@/components/ui/badge";
import { Card, CardDescription, CardTitle } from "@/components/ui/card";
import { bytes, dateTime, duration } from "@/lib/format";
import { type Edge, layout, type Placed } from "@/lib/timeline";
import { cn } from "@/lib/utils";
import { m } from "@/paraglide/messages";
import { versionReason } from "./version-label";

// The graph's own units, 16 of them to a rem: rows and lines grow together with the font size.
const ROW = 64;
const LANE = 22;
const rem = (units: number) => `${units / 16}rem`;
const x = (lane: number) => 10 + lane * LANE;
const y = (row: number) => row * ROW + ROW / 2;

type Node = Placed<VersionRow & { id: string; parent: string | null; createdAt: string }>;

type Tone = "head" | "branch" | "other";

/** The current state's line is drawn in the colour that says "current" everywhere, a branch in the
 * warning colour, everything else neutral. While a conflict is open, its states (`choices`) look
 * alike: none of them is the right one before the person chose. */
function tone({ mainline, version }: Node, choices: ReadonlySet<string>): Tone {
  if (choices.size > 0) return choices.has(version.id) ? "branch" : "other";
  if (mainline) return "head";
  return version.isBranch ? "branch" : "other";
}

const dot = { head: "fill-success", branch: "fill-warning", other: "fill-card" };
const stroke = { head: "stroke-success", branch: "stroke-warning", other: "stroke-muted-foreground" };

function edgePath({ from, to }: Edge): string {
  const [x1, y1, x2, y2] = [x(from.lane), y(from.row), x(to.lane), y(to.row)];
  if (x1 === x2) return `M${x1} ${y1}V${y2}`;
  const bend = y2 - ROW * 0.75;
  return `M${x1} ${y1}V${bend}C${x1} ${bend + ROW * 0.4} ${x2} ${y2 - ROW * 0.4} ${x2} ${y2}`;
}

function Graph({
  nodes,
  edges,
  lanes,
  choices,
}: {
  nodes: Node[];
  edges: Edge[];
  lanes: number;
  choices: ReadonlySet<string>;
}) {
  const byRow = new Map(nodes.map((n) => [n.row, n]));
  const [width, height] = [x(lanes - 1) + 10, nodes.length * ROW];
  return (
    <svg
      aria-hidden="true"
      className="pointer-events-none absolute top-0 left-0"
      viewBox={`0 0 ${width} ${height}`}
      style={{ width: rem(width), height: rem(height) }}
    >
      {edges.map((e) => {
        const child = byRow.get(e.from.row);
        return (
          <path
            key={`${e.from.row}-${e.to.row}`}
            d={edgePath(e)}
            className={cn("fill-none", child ? stroke[tone(child, choices)] : stroke.other)}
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
              className="fill-none stroke-muted-foreground"
              strokeWidth={1.5}
            />
          )}
          <circle
            cx={x(n.lane)}
            cy={y(n.row)}
            r={n.version.isHead ? 5.5 : 4.5}
            className={cn(
              n.version.isHead || n.version.isBranch ? dot[tone(n, choices)] : dot.other,
              stroke[tone(n, choices)],
            )}
            strokeWidth={2}
          />
        </g>
      ))}
    </svg>
  );
}

/** What a version is, next to its time. Where the row is too narrow, the text ends in dots. */
function Tag({ variant, text }: { variant: "success" | "warning" | "outline"; text: string }) {
  return (
    <Badge variant={variant} title={text} className="h-5 min-w-0 px-1.5 text-[11px]">
      <span className="truncate">{text}</span>
    </Badge>
  );
}

function Row({
  node,
  choice,
  selected,
  indent,
  onSelect,
}: {
  node: Node;
  /** One of the states an open conflict asks about. */
  choice: boolean;
  selected: boolean;
  indent: number;
  onSelect: () => void;
}) {
  const row = node.version;
  const played = row.meta.trigger === "session" && row.meta.sessionSeconds;
  return (
    <li style={{ height: rem(ROW) }} className="py-1">
      <button
        type="button"
        aria-pressed={selected}
        onClick={onSelect}
        style={{ paddingLeft: rem(indent) }}
        className={cn(
          "flex h-full w-full items-center gap-3 rounded-lg border pr-3 text-left text-sm focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring",
          selected ? "border-border-strong bg-accent" : "border-transparent hover:bg-accent/60",
        )}
      >
        <span className="flex min-w-0 flex-1 flex-col gap-1">
          <span className="flex min-w-0 items-center gap-2 overflow-hidden whitespace-nowrap">
            <span className="shrink-0 font-medium">{dateTime(row.meta.createdAt)}</span>
            {choice && <Tag variant="warning" text={m.badge_choice({ device: row.deviceName })} />}
            {row.isHead && !choice && <Tag variant="success" text={m.badge_head()} />}
            {row.isBranch && !choice && <Tag variant="warning" text={m.badge_branch()} />}
            {node.forkPoint && <Tag variant="outline" text={m.timeline_ancestor()} />}
            {/* On a phone there is no room for them; the list of devices below says it too. */}
            <span className="flex min-w-0 gap-2 max-sm:hidden">
              {row.onDevices.map((d) => (
                <Tag key={d} variant="outline" text={m.on_devices({ devices: d })} />
              ))}
            </span>
            {row.pinned && <Tag variant="outline" text={m.badge_pinned()} />}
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
        <span className="hidden shrink-0 text-xs tabular-nums text-muted-foreground sm:inline">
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
  openBranches,
  selected,
  onSelect,
}: {
  versions: VersionRow[];
  /** The open conflict's states next to the current one. */
  openBranches: readonly string[];
  selected: string | undefined;
  onSelect: (id: string) => void;
}) {
  const { nodes, edges, lanes } = layout(
    versions.map((v) => ({ ...v, id: v.meta.id, parent: v.meta.parent, createdAt: v.meta.createdAt })),
  );
  const choices = new Set(
    openBranches.length > 0
      ? [...openBranches, ...versions.filter((v) => v.isHead).map((v) => v.meta.id)]
      : [],
  );
  const indent = x(lanes - 1) + 22;
  return (
    <Card className="flex min-w-0 flex-[1_1_400px] flex-col gap-3 p-5">
      <div className="flex flex-col gap-0.5">
        <CardTitle>{m.versions_title()}</CardTitle>
        <CardDescription>{m.versions_text()}</CardDescription>
      </div>
      <div className="relative">
        <Graph nodes={nodes} edges={edges} lanes={lanes} choices={choices} />
        <ol className="flex flex-col" aria-label={m.versions_title()}>
          {nodes.map((n) => (
            <Row
              key={n.version.id}
              node={n}
              choice={choices.has(n.version.id)}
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
