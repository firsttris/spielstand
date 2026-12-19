import { describe, expect, it } from "vitest";
import type { Device } from "@/bindings/Device";
import type { GameSummary } from "@/bindings/GameSummary";
import { needs } from "./needs";

const game = (id: string, patch: Partial<GameSummary> = {}): GameSummary => ({
  id,
  title: null,
  head: null,
  headDeviceName: null,
  versions: 1,
  conflict: false,
  playingOn: null,
  behind: [],
  overwritten: false,
  mode: "sync",
  cover: false,
  ...patch,
});

const device = (name: string, outdated: boolean) => ({ id: name, name, outdated }) as Device;

describe("needs", () => {
  it("lists conflicts, then older saves put back, then outdated agents", () => {
    const list = needs(
      [game("A"), game("B", { overwritten: true }), game("C", { conflict: true })],
      [device("Deck", false), device("Desktop", true)],
    );
    expect(list.map((n) => [n.kind, n.kind === "update" ? n.device.name : n.game.id])).toEqual([
      ["conflict", "C"],
      ["overwritten", "B"],
      ["update", "Desktop"],
    ]);
  });

  it("is empty when everything is fine", () => {
    expect(needs([game("A")], [device("Deck", false)])).toEqual([]);
  });
});
