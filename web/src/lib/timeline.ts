/** Lays out a game's versions as a graph: one lane per line of descent, newest at the top. */

/** What the layout needs of a version. */
export type Node = { id: string; parent: string | null; createdAt: string; isHead: boolean };

export type Placed<T extends Node> = {
  version: T;
  /** Row from the top, and the lane (column) of the version's dot. */
  row: number;
  lane: number;
  /** Lane 0 is the current state and its ancestors; the others branch off. */
  mainline: boolean;
  /** Two or more versions grew from this one: where a fork starts. */
  forkPoint: boolean;
};

/** A line from a version down to its parent. */
export type Edge = { from: { row: number; lane: number }; to: { row: number; lane: number } };

export type Timeline<T extends Node> = { nodes: Placed<T>[]; edges: Edge[]; lanes: number };

/** Newest first, but never a parent above one of its children: a version's time comes from its
 * device's clock, and two devices' clocks may disagree. */
function order<T extends Node>(versions: readonly T[]): T[] {
  const rest = [...versions].sort((a, b) => b.createdAt.localeCompare(a.createdAt));
  const unplacedChildren = new Map<string, number>();
  for (const v of rest)
    if (v.parent) unplacedChildren.set(v.parent, (unplacedChildren.get(v.parent) ?? 0) + 1);
  const ordered: T[] = [];
  while (rest.length > 0) {
    // A cycle cannot happen, but must not hang the page either: then the newest goes first.
    const i = Math.max(
      0,
      rest.findIndex((v) => !unplacedChildren.get(v.id)),
    );
    const next = rest.splice(i, 1)[0] as T;
    ordered.push(next);
    if (next.parent) unplacedChildren.set(next.parent, (unplacedChildren.get(next.parent) ?? 1) - 1);
  }
  return ordered;
}

/** Each lane remembers the version it waits for (the parent of the dot above it). A version
 * takes the lane that waits for it, or the first free one; lane 0 waits for the current state from
 * the start, so its line of descent is the straight one. Pure: the same versions give the same picture. */
export function layout<T extends Node>(versions: readonly T[]): Timeline<T> {
  const sorted = order(versions);
  const known = new Set(sorted.map((v) => v.id));
  const children = new Map<string, number>();
  for (const v of sorted) {
    if (v.parent && known.has(v.parent)) children.set(v.parent, (children.get(v.parent) ?? 0) + 1);
  }
  const head = sorted.find((v) => v.isHead);
  const waiting: (string | null)[] = head ? [head.id] : [];
  const mainline = new Set<string>();
  for (let id: string | null | undefined = head?.id; id && known.has(id); ) {
    mainline.add(id);
    id = sorted.find((v) => v.id === id)?.parent;
  }

  const nodes: Placed<T>[] = sorted.map((version, row) => {
    let lane = waiting.indexOf(version.id);
    if (lane === -1) lane = waiting.indexOf(null);
    if (lane === -1) lane = waiting.length;
    // Other lanes that waited for this version end here: their branches grew from it.
    for (let i = 0; i < waiting.length; i++) if (i !== lane && waiting[i] === version.id) waiting[i] = null;
    waiting[lane] = version.parent && known.has(version.parent) ? version.parent : null;
    return {
      version,
      row,
      lane,
      mainline: mainline.has(version.id),
      forkPoint: (children.get(version.id) ?? 0) > 1,
    };
  });

  const byId = new Map(nodes.map((n) => [n.version.id, n]));
  const edges: Edge[] = nodes.flatMap((n) => {
    const parent = n.version.parent ? byId.get(n.version.parent) : undefined;
    return parent ? [{ from: { row: n.row, lane: n.lane }, to: { row: parent.row, lane: parent.lane } }] : [];
  });
  const lanes = Math.max(1, ...nodes.map((n) => n.lane + 1));
  return { nodes, edges, lanes };
}
