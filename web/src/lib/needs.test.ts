import { describe, expect, it } from "vitest";
import type { Device } from "@/bindings/Device";
import type { GameSummary } from "@/bindings/GameSummary";
import { needs, notEverywhere } from "./needs";

const game = (id: string, patch: Partial<GameSummary> = {}): GameSummary => ({
  id,
  title: null,
  head: null,
  headDeviceName: null,
  versions: 1,
  hidden: false,
  conflict: false,
  playingOn: null,
  behind: [],
  stuck: [],
  overwritten: false,
  mode: "sync",
  cover: null,
  ...patch,
});

const device = (name: string, outdated: boolean) => ({ id: name, name, outdated }) as Device;

describe("needs", () => {
  it("lists conflicts, then older saves put back, then outdated agents", () => {
    const list = needs(
      [game("A"), game("B", { overwritten: true }), game("C", { conflict: true })],
      [device("Deck", false), device("Desktop", true), device("Office", true)],
    );
    expect(
      list.map((n) => [
        n.kind,
        n.kind === "update" ? n.devices.map((d) => d.name).join() : "game" in n ? n.game.id : n.kind,
      ]),
    ).toEqual([
      ["conflict", "C"],
      ["overwritten", "B"],
      ["update", "Desktop,Office"],
    ]);
  });

  it("lists games stuck on a device after what is in danger, but not ones merely behind", () => {
    const list = needs(
      [game("A", { stuck: ["Deck"] }), game("B", { behind: ["Deck"] }), game("C", { overwritten: true })],
      [device("Desktop", true)],
    );
    expect(list.map((n) => n.kind)).toEqual(["overwritten", "stuck", "update"]);
  });

  it("counts the games that are not at the current state everywhere", () => {
    expect(notEverywhere([game("A"), game("B", { behind: ["Deck", "Desktop"] })])).toBe(1);
  });

  it("is empty when everything is fine", () => {
    expect(needs([game("A")], [device("Deck", false)])).toEqual([]);
  });

  it("lists a failing mirror before the agents, so the overview never says all is fine then", () => {
    const mirror = { enabled: true, remote: "gdrive:x", pending: 3, lastOk: null, lastError: "no token" };
    expect(needs([], [device("Desktop", true)], mirror).map((n) => n.kind)).toEqual(["mirror", "update"]);
    expect(needs([], [], { ...mirror, lastError: null })).toEqual([]);
    expect(needs([], [], { ...mirror, enabled: false })).toEqual([]);
  });
});

it("a hidden game asks only when saves are at stake", () => {
  const stuck = { ...game("A"), hidden: true, stuck: ["Deck"], behind: ["Deck"] };
  expect(needs([stuck], [])).toEqual([]);
  expect(notEverywhere([stuck])).toBe(0);
  expect(needs([{ ...stuck, conflict: true }], []).map((n) => n.kind)).toEqual(["conflict"]);
});
