import { describe, expect, it } from "vitest";
import type { GameSummary } from "@/bindings/GameSummary";
import { defaultSort, nextSort, sortFromSearch, sortGames } from "./game-sort";

const game = (id: string, more: Partial<GameSummary> = {}): GameSummary => ({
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
  ...more,
});

const savedAt = (createdAt: string, deviceName: string) => ({
  head: { id: "v", contentHash: "h", device: "d", createdAt },
  headDeviceName: deviceName,
});

const ids = (games: GameSummary[]) => games.map((g) => g.id);

const games = [
  game("Celeste", savedAt("2026-12-01T10:00:00Z", "Deck")),
  game("Hades II", { ...savedAt("2026-11-01T10:00:00Z", "Office"), playingOn: "Deck" }),
  game("Balatro", savedAt("2026-12-20T10:00:00Z", "Living room")),
  game("Imported"),
  game("Stardew Valley", { ...savedAt("2026-10-01T10:00:00Z", "Office"), conflict: true }),
];

describe("sorting the games", () => {
  it("puts a game stuck on a PC before the ones that need nobody", () => {
    const stuck = game("Zelda", { ...savedAt("2026-10-01T10:00:00Z", "Office"), stuck: ["Deck"] });
    expect(ids(sortGames([...games, stuck], defaultSort)).slice(0, 3)).toEqual([
      "Stardew Valley",
      "Zelda",
      "Hades II",
    ]);
  });

  it("by default puts what needs you first, in the order of the status column, then goes by name", () => {
    expect(ids(sortGames(games, defaultSort))).toEqual([
      "Stardew Valley",
      "Hades II",
      "Imported",
      "Balatro",
      "Celeste",
    ]);
  });

  it("starts with the game being played, then the last saved, and games without a save last", () => {
    const played = nextSort(defaultSort, "played");
    expect(played).toEqual({ key: "played", dir: "desc" });
    expect(ids(sortGames(games, played))).toEqual([
      "Hades II",
      "Balatro",
      "Celeste",
      "Stardew Valley",
      "Imported",
    ]);
    expect(ids(sortGames(games, nextSort(played, "played")))).toEqual([
      "Stardew Valley",
      "Celeste",
      "Balatro",
      "Hades II",
      "Imported",
    ]);
  });

  it("sorts by name and by device both ways, with games of one device by name", () => {
    expect(ids(sortGames(games, { key: "name", dir: "desc" }))).toEqual([
      "Stardew Valley",
      "Imported",
      "Hades II",
      "Celeste",
      "Balatro",
    ]);
    expect(ids(sortGames(games, { key: "device", dir: "asc" }))).toEqual([
      "Celeste",
      "Balatro",
      "Hades II",
      "Stardew Valley",
      "Imported",
    ]);
  });

  it("reads the order from the address and ignores what it does not know", () => {
    expect(sortFromSearch({ sort: "played" })).toEqual({ key: "played", dir: "desc" });
    expect(sortFromSearch({ sort: "name", dir: "desc" })).toEqual({ key: "name", dir: "desc" });
    expect(sortFromSearch({ sort: "size", dir: "asc" })).toBeUndefined();
    expect(sortFromSearch({ sort: "name", dir: "up" })).toEqual({ key: "name", dir: "asc" });
  });
});
