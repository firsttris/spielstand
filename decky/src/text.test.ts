import { describe, expect, test } from "bun:test";
import type { Conflict, Status } from "./agent";
import { choice, langOf, means, nameOf, stateLines, trouble } from "./text";

const conflict: Conflict = {
  game: "Hades",
  title: null,
  mineAt: "2026-12-24T18:00:00Z",
  theirs: { id: "v2", device: "id-1", deviceName: "Wohnzimmer", createdAt: "2026-12-24T19:00:00Z" },
};
const status: Status = {
  device: "Steam Deck",
  server: "http://home:8467",
  online: true,
  games: 3,
  pending: 0,
  conflicts: [conflict],
};

describe("the texts", () => {
  test("follow Steam's language, English for any but German", () => {
    expect([langOf("de-DE"), langOf("en-US"), langOf("fr")]).toEqual(["de", "en", "en"]);
  });

  test("say what waits, also without the server", () => {
    expect(stateLines("en", status)).toEqual({
      label: "Steam Deck · 3 games",
      detail: "Everything is uploaded",
    });
    expect(stateLines("de", { ...status, pending: 2 }).detail).toBe("2 Stände warten auf den Upload");
    const offline = stateLines("en", { ...status, online: false, pending: 1 }).detail;
    expect(offline).toContain("not reachable");
    expect(offline).toContain("1 state waits");
  });

  test("name both states of a conflict and what choosing one does", () => {
    expect(choice("de", conflict, "theirs").label).toBe("Stand von Wohnzimmer laden");
    expect(choice("en", conflict, "mine").saved).toStartWith("saved ");
    expect(choice("en", { ...conflict, mineAt: null }, "mine").saved).toBe("");
    expect(means("en", conflict, "theirs")).toContain("This device's state stays a version");
  });

  test("fall back to ids where there is no name", () => {
    expect(nameOf({ ...conflict, title: "Zelda" })).toBe("Zelda");
    const unnamed = {
      ...conflict,
      theirs: { id: "v2", device: "id-1", createdAt: conflict.theirs.createdAt },
    };
    expect(choice("en", unnamed, "theirs").label).toBe("Load the state of id-1");
  });

  test("pass on the agent's own reason", () => {
    const running = { ok: false, problem: "failed" as const, text: "Hades is running; quit it first." };
    expect(trouble("en", running)).toBe(running.text);
    expect(trouble("en", { ...running, text: "" })).toBe("That did not work.");
    expect(trouble("de", { ok: false, problem: "missing", text: "ENOENT" })).toContain("nicht installiert");
  });
});
