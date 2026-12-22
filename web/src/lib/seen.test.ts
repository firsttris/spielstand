import { describe, expect, it } from "vitest";
import { ApiError } from "./api";
import { otherError, seenOf, stateChanged } from "./seen";

describe("seen", () => {
  it("sends back the head and the open branches the page showed", () => {
    expect(seenOf({ head: "v2", openBranches: ["b1"] })).toEqual({ head: "v2", openBranches: ["b1"] });
  });

  it("tells a changed state from other refusals", () => {
    const changed = new ApiError(409, "the game's state changed since it was shown", "stateChanged");
    const offline = new ApiError(409, "Das Gerät ist nicht verbunden", "deviceOffline");
    expect(stateChanged(changed)).toBe(true);
    expect(stateChanged(offline)).toBe(false);
    expect(stateChanged(new Error(changed.message))).toBe(false);
    expect([otherError(changed), otherError(offline), otherError(null)]).toEqual([null, offline, null]);
  });
});
