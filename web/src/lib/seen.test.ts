import { describe, expect, it } from "vitest";
import { ApiError } from "./api";
import { STATE_CHANGED, seenOf, stateChanged } from "./seen";

describe("seen", () => {
  it("sends back the head and the open branches the page showed", () => {
    expect(seenOf({ head: "v2", openBranches: ["b1"] })).toEqual({ head: "v2", openBranches: ["b1"] });
  });

  it("tells a changed state from other refusals", () => {
    expect(stateChanged(new ApiError(409, STATE_CHANGED))).toBe(true);
    expect(stateChanged(new ApiError(409, "Das Gerät ist nicht verbunden"))).toBe(false);
    expect(stateChanged(new Error(STATE_CHANGED))).toBe(false);
  });
});
