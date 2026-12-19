import { describe, expect, it } from "vitest";
import { groupByDay } from "./activity";

const at = (day: number, h: number, min: number) => ({
  at: new Date(2026, 11, day, h, min, 30).toISOString(),
});

describe("groupByDay", () => {
  it("groups by local day and shows a time only where it changes", () => {
    const now = new Date(2026, 11, 19, 20, 0);
    const groups = groupByDay(
      [at(19, 19, 44), at(19, 19, 44), at(19, 19, 44), at(19, 18, 2), at(18, 9, 0), at(14, 9, 0)],
      now,
    );
    expect(groups.map((g) => [g.day, g.daysAgo])).toEqual([
      ["2026-12-19", 0],
      ["2026-12-18", 1],
      ["2026-12-14", 5],
    ]);
    expect(groups[0]?.items.map((i) => i.showTime)).toEqual([true, false, false, true]);
    expect(groups[1]?.items.map((i) => i.showTime)).toEqual([true]);
  });

  it("is empty for no events", () => {
    expect(groupByDay([])).toEqual([]);
  });
});
