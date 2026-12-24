import { describe, expect, it } from "vitest";
import { middleEllipsis, splitLast } from "./path";

describe("middleEllipsis", () => {
  it("leaves short paths alone", () => {
    expect(middleEllipsis("~/Games/Hades")).toBe("~/Games/Hades");
  });

  it("keeps the start and the end at folder boundaries", () => {
    const long = "/home/tristan/Games/Hades II/prefix/drive_c/users/steamuser/AppData/Roaming/Hades";
    const short = middleEllipsis(long, 48);
    expect(short.length).toBeLessThanOrEqual(48);
    expect(short).toBe("/home/tristan/…/AppData/Roaming/Hades");
  });

  it("cuts inside a name when there is no separator near", () => {
    const short = middleEllipsis("a".repeat(100), 20);
    expect(short).toBe(`${"a".repeat(7)}…${"a".repeat(12)}`);
  });
});

describe("splitLast", () => {
  it.each([
    ["~/Games/Hades II", "~/Games", "/Hades II"],
    ["~/Games/Hades/", "~/Games", "/Hades/"],
    ["/saves", "", "/saves"],
    ["save.dat", "", "save.dat"],
  ])("%s", (path, folders, name) => {
    expect(splitLast(path)).toEqual([folders, name]);
  });
});
