import { describe, expect, it } from "vitest";
import { layout, type Node } from "./timeline";

const v = (id: string, parent: string | null, hour: number, isHead = false): Node => ({
  id,
  parent,
  createdAt: `2026-12-19T${String(hour).padStart(2, "0")}:00:00Z`,
  isHead,
});

const lanes = (t: ReturnType<typeof layout>) =>
  Object.fromEntries(t.nodes.map((n) => [n.version.id, n.lane]));

describe("layout", () => {
  it("puts a straight history on one lane, newest first", () => {
    const t = layout([v("a", null, 1), v("b", "a", 2), v("c", "b", 3, true)]);
    expect(t.nodes.map((n) => n.version.id)).toEqual(["c", "b", "a"]);
    expect(lanes(t)).toEqual({ a: 0, b: 0, c: 0 });
    expect(t.lanes).toBe(1);
    expect(t.edges).toEqual([
      { from: { row: 0, lane: 0 }, to: { row: 1, lane: 0 } },
      { from: { row: 1, lane: 0 }, to: { row: 2, lane: 0 } },
    ]);
    expect(t.nodes.some((n) => n.forkPoint)).toBe(false);
  });

  it("shows a conflict as a fork from the common ancestor, the head's line on lane 0", () => {
    // The branch is newer than the head (Stardew Valley in the demo).
    const t = layout([v("base", null, 1), v("head", "base", 2, true), v("branch", "base", 3)]);
    expect(lanes(t)).toEqual({ branch: 1, head: 0, base: 0 });
    const base = t.nodes.find((n) => n.version.id === "base");
    expect(base?.forkPoint).toBe(true);
    expect(t.nodes.find((n) => n.version.id === "branch")?.mainline).toBe(false);
    expect(t.edges).toContainEqual({ from: { row: 0, lane: 1 }, to: { row: 2, lane: 0 } });
    expect(t.lanes).toBe(2);
  });

  it("reuses a lane once its branch has joined", () => {
    const t = layout([
      v("a", null, 1),
      v("b", "a", 2),
      v("x", "a", 3),
      v("c", "b", 4),
      v("y", "c", 5),
      v("d", "c", 6, true),
    ]);
    expect(lanes(t)).toEqual({ d: 0, y: 1, c: 0, x: 1, b: 0, a: 0 });
    expect(t.lanes).toBe(2);
  });

  it("starts versions whose parent is gone (retention) on a lane of their own", () => {
    const t = layout([v("old", "deleted", 1), v("new", "old", 2, true), v("imported", null, 0)]);
    expect(lanes(t)).toEqual({ new: 0, old: 0, imported: 0 });
    expect(t.edges).toHaveLength(1);
  });

  it("follows ancestry, not clocks: a parent from a device whose clock runs ahead stays below", () => {
    // The desktop's clock is an hour ahead: its version b looks newer than the Deck's c built on it.
    const t = layout([v("a", null, 1), v("b", "a", 4), v("c", "b", 3, true)]);
    expect(t.nodes.map((n) => n.version.id)).toEqual(["c", "b", "a"]);
    expect(lanes(t)).toEqual({ a: 0, b: 0, c: 0 });
    for (const e of t.edges) expect(e.to.row).toBeGreaterThan(e.from.row);
  });

  it("works without a head (imported only)", () => {
    const t = layout([v("a", null, 1), v("b", null, 2)]);
    expect(lanes(t)).toEqual({ b: 0, a: 0 });
    expect(t.edges).toEqual([]);
  });
});
