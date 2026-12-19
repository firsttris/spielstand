import { describe, expect, it } from "vitest";
import { diffFiles, shortPath } from "./diff";

const f = (path: string, sha256: string, size = 1) => ({ path, sha256, size });

describe("diffFiles", () => {
  it("names what loading a version does", () => {
    const changes = diffFiles(
      [f("a", "1"), f("b", "2", 10), f("gone", "3", 7)],
      [f("a", "1"), f("b", "9", 20), f("new", "4")],
    );
    expect(changes).toEqual([
      { path: "b", change: "replaced", size: 20 },
      { path: "new", change: "added", size: 1 },
      { path: "gone", change: "removed", size: 7 },
      { path: "a", change: "same", size: 1 },
    ]);
  });

  it("shortens paths to the recognisable tail", () => {
    expect(shortPath("<root:steam>/steamapps/compatdata/1/pfx/Saves/slot.sav")).toBe("Saves/slot.sav");
    expect(shortPath("a/b")).toBe("a/b");
  });
});
