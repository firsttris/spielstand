import { describe, expect, it } from "vitest";
import { writeClipboard } from "./use-copy";

describe("writeClipboard", () => {
  it("says copied only when the clipboard took the text", async () => {
    const got: string[] = [];
    expect(await writeClipboard("x", { writeText: async (t) => void got.push(t) })).toBe("copied");
    expect(got).toEqual(["x"]);
  });

  it("fails without a clipboard (plain HTTP) and when it refuses", async () => {
    expect(await writeClipboard("x", undefined)).toBe("failed");
    expect(await writeClipboard("x", { writeText: () => Promise.reject(new Error("denied")) })).toBe(
      "failed",
    );
  });
});
