import { describe, expect, it } from "vitest";
import type { VersionRow } from "@/bindings/VersionRow";
import { bringBack } from "./bring-back";

const row = (id: string, parent: string | null, mergedFrom: string | null = null) =>
  ({ meta: { id, parent, mergedFrom } }) as VersionRow;
const game = (head: string | null, versions: VersionRow[], conflict = false) => ({
  head,
  versions,
  conflict,
});

describe("what brings the newer state back", () => {
  it("is the current state when it is the lost one, or was played on from it", () => {
    const versions = [row("v3", "v2"), row("v2", "v1"), row("v1", null)];
    expect(bringBack(game("v1", versions), "v1")).toMatchObject({ version: "v1", playedOn: false });
    expect(bringBack(game("v3", versions, true), "v1")).toEqual({
      version: "v3",
      playedOn: true,
      replaces: undefined,
      endsConflict: false,
    });
  });

  it("follows both parents of a state that keeps both", () => {
    const versions = [row("both", "a", "b"), row("b", "v1"), row("a", "v1"), row("v1", null)];
    expect(bringBack(game("both", versions), "b").version).toBe("both");
  });

  it("is the lost one when the current state does not build on it, and says what it replaces", () => {
    const versions = [row("b", "v1"), row("a", "v1"), row("v1", null)];
    const back = bringBack(game("b", versions, true), "a");
    expect(back).toMatchObject({ version: "a", playedOn: false, endsConflict: true });
    expect(back.replaces?.meta.id).toBe("b");
  });

  it("replaces nothing when it moves the current state forward", () => {
    const versions = [row("a", "v1"), row("v1", null)];
    expect(bringBack(game("v1", versions), "a")).toMatchObject({ version: "a", replaces: undefined });
    expect(bringBack(game(null, versions), "a")).toMatchObject({ version: "a", replaces: undefined });
  });
});
