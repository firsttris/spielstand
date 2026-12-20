import { describe, expect, it } from "vitest";
import type { SteamGridDbStatus } from "@/bindings/SteamGridDbStatus";
import { canChoose, coverActions, hitLabel } from "./cover";

const status = (s: Partial<SteamGridDbStatus>): SteamGridDbStatus => ({
  key: "saved",
  enabled: true,
  rejected: false,
  ...s,
});

describe("cover actions", () => {
  it("chooses only with a key and covers switched on", () => {
    expect(canChoose(status({}))).toBe(true);
    expect(canChoose(status({ key: "environment" }))).toBe(true);
    expect(canChoose(status({ key: "none" }))).toBe(false);
    expect(canChoose(status({ enabled: false }))).toBe(false);
    expect(canChoose(undefined)).toBe(false);
  });

  it("removes a cover that is there and hands a choice by hand back", () => {
    expect(coverActions("steam", true, status({}))).toEqual({ choose: true, remove: true, automatic: false });
    expect(coverActions("none", false, status({ key: "none" }))).toEqual({
      choose: false,
      remove: false,
      automatic: false,
    });
    expect(coverActions("chosen", true, status({})).automatic).toBe(true);
    expect(coverActions("removed", false, status({}))).toEqual({
      choose: true,
      remove: false,
      automatic: true,
    });
  });

  it("tells two games of one name apart by their year", () => {
    expect(hitLabel({ id: 2, name: "Pixel Quest", year: 2019, verified: true })).toBe("Pixel Quest (2019)");
    expect(hitLabel({ id: 3, name: "Pixel Quest", year: null, verified: false })).toBe("Pixel Quest");
  });
});
