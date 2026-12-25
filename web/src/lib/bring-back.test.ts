import { describe, expect, it } from "vitest";
import type { VersionRow } from "@/bindings/VersionRow";
import { bringBack } from "./bring-back";

const row = (id: string) => ({ meta: { id } }) as VersionRow;
const game = (head: string | null, conflict = false) => ({ head, versions: [row("a"), row("b")], conflict });
const lost = (headBuildsOnLost: boolean, lostBuildsOnHead: boolean) => ({
  lostVersion: "a",
  headBuildsOnLost,
  lostBuildsOnHead,
});

describe("what brings the newer state back", () => {
  it("is the current state when it is the lost one, or was played on from it", () => {
    expect(bringBack(game("a"), lost(true, true))).toMatchObject({ version: "a", playedOn: false });
    expect(bringBack(game("b", true), lost(true, false))).toEqual({
      version: "b",
      playedOn: true,
      replaces: undefined,
      endsConflict: false,
    });
  });

  it("is the lost one when the current state does not build on it, and says what it replaces", () => {
    const back = bringBack(game("b", true), lost(false, false));
    expect(back).toMatchObject({ version: "a", playedOn: false, endsConflict: true });
    expect(back.replaces?.meta.id).toBe("b");
  });

  it("replaces nothing when it moves the current state forward", () => {
    expect(bringBack(game("b"), lost(false, true))).toMatchObject({ version: "a", replaces: undefined });
    expect(bringBack(game(null), lost(false, true))).toMatchObject({ version: "a", replaces: undefined });
  });
});
