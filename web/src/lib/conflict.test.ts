import { describe, expect, it } from "vitest";
import type { ConflictView } from "@/bindings/ConflictView";
import { cell, changedFiles } from "./conflict";

const view = (files: ConflictView["files"], ancestor = true): ConflictView => ({
  ancestor: ancestor ? { id: "v1", deviceName: "Desktop", createdAt: "2026-12-01T10:00:00Z" } : null,
  sides: [
    { version: "v3", playedSeconds: 4500, versionsSince: 2 },
    { version: "b1", playedSeconds: 1200, versionsSince: 1 },
  ],
  files,
  canKeepBoth: false,
});

describe("conflict", () => {
  it("counts the files each side changed since the ancestor", () => {
    const v = view([
      {
        path: "slot1",
        ancestorSize: 3,
        sides: [
          { size: 14, change: "changed" },
          { size: 3, change: "unchanged" },
        ],
        sidesAgree: false,
        clash: false,
      },
      {
        path: "slot2",
        ancestorSize: null,
        sides: [
          { size: null, change: "absent" },
          { size: 9, change: "added" },
        ],
        sidesAgree: false,
        clash: false,
      },
    ]);
    expect(changedFiles(v, 0)).toBe(1);
    expect(changedFiles(v, 1)).toBe(1);
  });

  it("without an ancestor says only what is there", () => {
    const files: ConflictView["files"] = [
      {
        path: "save",
        ancestorSize: null,
        sides: [
          { size: 4, change: null },
          { size: null, change: null },
        ],
        sidesAgree: false,
        clash: false,
      },
    ];
    const [here, there] = files[0]?.sides ?? [];
    expect(here && cell(here)).toBe("present");
    expect(there && cell(there)).toBe("missing");
    expect(changedFiles(view(files, false), 1)).toBe(1);
  });
});
