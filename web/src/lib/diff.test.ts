import { describe, expect, it } from "vitest";
import { diffFiles, shortPaths } from "./diff";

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
    const path = "<root:steam>/steamapps/compatdata/1/pfx/Saves/slot.sav";
    expect(shortPaths([path, "a/b"]).get(path)).toBe("Saves/slot.sav");
    expect(shortPaths(["a/b"]).get("a/b")).toBe("a/b");
  });

  it("keeps the part that tells apart paths that would look the same", () => {
    const short = shortPaths([
      "<home>/.bs5/BS5Save_0.000",
      "/var/home/tristan/.bs5/BS5Save_0.000",
      "<home>/.bs5/vt7.ini",
      "<root:steam>/userdata/1/remote/slot.sav",
      "<root:steam>/userdata/2/remote/slot.sav",
    ]);
    expect(Object.fromEntries(short)).toEqual({
      "<home>/.bs5/BS5Save_0.000": "<home>/.bs5/BS5Save_0.000",
      "/var/home/tristan/.bs5/BS5Save_0.000": "tristan/.bs5/BS5Save_0.000",
      "<home>/.bs5/vt7.ini": ".bs5/vt7.ini",
      "<root:steam>/userdata/1/remote/slot.sav": "1/remote/slot.sav",
      "<root:steam>/userdata/2/remote/slot.sav": "2/remote/slot.sav",
    });
    expect(Object.fromEntries(shortPaths(["a/b", "/a/b"]))).toEqual({ "a/b": "a/b", "/a/b": "/a/b" });
  });
});
