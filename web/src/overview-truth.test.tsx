import { QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRouter, RouterProvider } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { CustomGameRow } from "@/bindings/CustomGameRow";
import type { GameSummary } from "@/bindings/GameSummary";
import type { MirrorStatus } from "@/bindings/MirrorStatus";
import { createQueryClient } from "@/lib/query-client";
import { routeTree } from "./routeTree.gen";

// The whole app against a stubbed server: what the pages say about the games is true, also later.

const NOW = new Date(2026, 11, 22, 23, 50);

const summary = (id: string, more: Partial<GameSummary> = {}): GameSummary => ({
  id,
  title: null,
  head: { id: "v", contentHash: "c", device: "d", deviceName: "Desk", createdAt: NOW.toISOString() },
  headDeviceName: "Desk",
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

const deck = {
  id: "deck",
  name: "Deck",
  hostname: "deck",
  os: "SteamOS",
  agentVersion: "1.0.0",
  online: true,
  lastSeen: NOW.toISOString(),
  playing: null as string | null,
  playingSince: null as string | null,
  pendingConflicts: 0,
  gameFolders: [],
  stellwerkAgent: false,
  laufzeit: false,
  outdated: false,
  canUpdate: true,
};

const custom = (name: string, proposedBy: string | null = null): CustomGameRow => ({
  game: { name, files: [`<xdgData>/${name}`], installDir: [], extend: false },
  proposedBy,
  proposedByName: proposedBy,
  changedAt: NOW.toISOString(),
});

const mirror: MirrorStatus = {
  enabled: true,
  remote: "gdrive:x",
  pending: 0,
  lastOk: NOW.toISOString(),
  lastError: null,
};

const server = {
  games: [] as GameSummary[],
  devices: [deck],
  activity: [] as object[],
  custom: [] as CustomGameRow[],
  sent: [] as { method: string; url: string; body: unknown }[],
  mirror,
  /** The code the server refuses changes with. */
  refusal: undefined as string | undefined,
  /** How long the server takes for a change. */
  slow: 0,
};

const answer = (path: string): unknown => {
  switch (path) {
    case "/api/session":
      return { setupRequired: false, loggedIn: true };
    case "/api/overview":
      return { devices: 1, devicesOnline: 1, games: 1, versions: 1, version: "1.0.0", mirror: server.mirror };
    case "/api/games":
      return server.games;
    case "/api/devices":
      return server.devices;
    case "/api/activity":
      return server.activity;
    case "/api/custom-games":
      return server.custom;
    case "/api/settings":
      return { defaultMode: "sync" };
    default:
      return { key: "none", enabled: true, rejected: false };
  }
};

beforeEach(() => {
  vi.useFakeTimers({ now: NOW });
  Object.assign(server, { games: [], devices: [deck], activity: [], custom: [], sent: [], slow: 0 });
  Object.assign(server, { mirror, refusal: undefined });
  vi.stubGlobal("scrollTo", () => {});
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    const { method = "GET", body } = init;
    if (method !== "GET") {
      server.sent.push({ method, url, body: body && JSON.parse(String(body)) });
      await new Promise((done) => setTimeout(done, server.slow));
      if (server.refusal)
        return new Response(JSON.stringify({ error: "no", code: server.refusal }), { status: 409 });
    }
    return new Response(JSON.stringify(answer(url.split("?")[0] ?? url)), {
      headers: { "content-type": "application/json" },
    });
  });
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

async function open(path: string) {
  const queryClient = createQueryClient();
  const history = createMemoryHistory({ initialEntries: [path] });
  const router = createRouter({ routeTree, context: { queryClient }, history });
  await router.load();
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  await wait(100);
}

const main = () => screen.getByRole("main").textContent ?? "";
const inSync = /Alles synchron|Everything in sync/;

describe("the overview", () => {
  it("says everything is in sync only when it is", async () => {
    server.games = [summary("A")];
    await open("/");
    expect(main()).toMatch(inSync);
    server.games = [summary("A"), summary("B", { behind: ["Deck"] })];
    await wait(6_000);
    expect(main()).not.toMatch(inSync);
    expect(main()).toMatch(/Nichts braucht dich gerade|Nothing needs you right now/);
    expect(main()).toMatch(/Bei 1 Spiel hat nicht jeder PC|1 game is not at the current state/);
    expect(screen.queryByRole("region", { name: /Braucht dich|Needs you/ })).toBeNull();
  });

  it("lists a game that waits for the person on a PC, and does not call it in sync", async () => {
    server.games = [summary("Hollow Knight", { stuck: ["Deck"] })];
    await open("/");
    const card = screen.getByRole("region", { name: /^(Braucht dich|Needs you)$/ });
    // Folded, it says how many there are.
    expect(within(card).queryByRole("listitem")).toBeNull();
    fireEvent.click(within(card).getByRole("button", { name: /^(Braucht dich|Needs you) 1$/ }));
    expect(card.textContent).toMatch(/Hollow Knight.*Deck/);
    expect(within(card).getByRole("link").getAttribute("href")).toBe("/games/Hollow%20Knight");
    const table = screen.getByRole("table");
    expect(table.textContent).toMatch(/Braucht dich: Deck|Needs you: Deck/);
    expect(main()).not.toMatch(/Synchron\b|In sync\b/);
  });

  it("shows a conflict unfolded, also one that comes later, unless it was folded by hand", async () => {
    localStorage.clear();
    server.games = [summary("Hollow Knight", { stuck: ["Deck"] })];
    await open("/");
    const rows = () => screen.queryAllByRole("listitem").length;
    const toggle = () => screen.getByRole("button", { name: /^(Braucht dich|Needs you) \d$/ });
    expect(rows()).toBe(0);
    server.games = [...server.games, summary("Hades II", { conflict: true })];
    await wait(6_000);
    expect(rows()).toBe(2);
    fireEvent.click(toggle());
    expect(rows()).toBe(0);
    await wait(6_000);
    expect(rows()).toBe(0);
  });
});

describe("times keep going when nothing new comes in", () => {
  const minute = /gerade eben|in dieser Minute|this minute|just now/;

  it("in the list of games", async () => {
    server.games = [summary("A")];
    await open("/games");
    expect(main()).toMatch(minute);
    await wait(5 * 60_000);
    expect(main()).toMatch(/vor [45] Minuten|[45] minutes ago/);
  });

  it("on a device's card", async () => {
    server.devices = [{ ...deck, online: false }];
    await open("/devices");
    expect(main()).toMatch(minute);
    await wait(5 * 60_000);
    expect(main()).toMatch(/vor [45] Minuten|[45] minutes ago/);
  });

  it("for the mirror", async () => {
    await open("/settings?tab=data");
    expect(main()).toMatch(minute);
    await wait(5 * 60_000);
    expect(main()).toMatch(/vor [45] Minuten|[45] minutes ago/);
  });

  it("over midnight in the activity", async () => {
    server.activity = [{ id: 1, at: NOW.toISOString(), deviceName: "Deck", game: null, kind: "paired" }];
    await open("/activity");
    expect(screen.getByRole("heading", { level: 2 }).textContent).toMatch(/Heute|Today/);
    await wait(12 * 60_000);
    expect(screen.getByRole("heading", { level: 2 }).textContent).toMatch(/Gestern|Yesterday/);
  });
});

it("the sidebar says that the mirror failed, also when nothing waits", async () => {
  server.mirror = { ...mirror, lastError: "no quota" };
  await open("/games");
  const sidebar = screen.getByRole("complementary").textContent;
  expect(sidebar).toMatch(/Spiegel: Fehler|mirror: error/);
  expect(sidebar).not.toMatch(/Spiegel aktuell|mirror current/);
});

describe("a proposed custom game", () => {
  const item = () => screen.getByRole("listitem", { name: "Tiny Farm" });
  const takeOver = async () => {
    fireEvent.click(within(item()).getByRole("button", { name: /Für alle PCs übernehmen|Take over/ }));
    await wait(100);
  };

  it("is taken over as it was shown, and shown anew when it changed", async () => {
    server.custom = [custom("Tiny Farm", "Deck")];
    await open("/settings?tab=games");
    server.custom = [{ ...custom("Tiny Farm", "Deck"), changedAt: "2026-12-23T00:00:00Z" }].map((row) => ({
      ...row,
      game: { ...row.game, files: ["<home>/other"] },
    }));
    server.refusal = "stateChanged";
    await takeOver();
    expect(server.sent[0]).toMatchObject({
      url: "/api/custom-games/Tiny%20Farm/take-over",
      body: { changedAt: NOW.toISOString() },
    });
    expect(within(item()).getByRole("alert").textContent).toMatch(/inzwischen geändert|has changed/);
    expect(within(item()).getByTitle("<home>/other")).toBeTruthy();
    server.refusal = undefined;
    await takeOver();
    expect(server.sent[1]?.body).toEqual({ changedAt: "2026-12-23T00:00:00Z" });
    expect(within(item()).queryByRole("alert")).toBeNull();
  });
});

it("a device's card names the game it plays, not its id", async () => {
  const id = "Switch 0100F2C0115B6000";
  server.games = [summary(id, { title: "Zelda" })];
  server.devices = [{ ...deck, playing: id, playingSince: NOW.toISOString() }];
  await open("/devices");
  expect(main()).toContain("Zelda");
  expect(main()).not.toContain(id);
});

describe("editing a custom game", () => {
  const item = (name: string) => screen.getByRole("listitem", { name });
  const press = async (where: HTMLElement, name: RegExp) => {
    fireEvent.click(within(where).getByRole("button", { name }));
    await wait(100);
  };
  const editor = () => screen.getByRole("form");
  const nameInput = () => screen.getByLabelText<HTMLInputElement>(/Name des Spiels|Name of the game/);
  const pathsInput = () => screen.getByLabelText<HTMLTextAreaElement>(/^(Pfade|Paths)$/);

  beforeEach(() => {
    server.custom = [custom("Indie Gmae"), custom("Tiny Farm", "Deck")];
  });

  it("keeps the name, says what is edited and leads to the form", async () => {
    await open("/settings?tab=games");
    await press(item("Indie Gmae"), /Bearbeiten|Edit/);
    expect(within(editor()).getByRole("heading").textContent).toMatch(
      /Indie Gmae bearbeiten|Edit Indie Gmae/,
    );
    expect(nameInput().readOnly).toBe(true);
    expect(document.activeElement).toBe(pathsInput());
    fireEvent.change(pathsInput(), { target: { value: "<home>/Indie/saves" } });
    await press(editor(), /Für alle PCs speichern|Save for every PC/);
    expect(server.sent).toEqual([
      {
        method: "PUT",
        url: "/api/custom-games",
        body: { name: "Indie Gmae", files: ["<home>/Indie/saves"], installDir: [], extend: false },
      },
    ]);
    expect([nameInput().value, nameInput().readOnly, pathsInput().value]).toEqual(["", false, ""]);
  });

  it("can be cancelled, and starts again from what is stored", async () => {
    await open("/settings?tab=games");
    await press(item("Indie Gmae"), /Bearbeiten|Edit/);
    fireEvent.change(pathsInput(), { target: { value: "x" } });
    await press(item("Indie Gmae"), /Bearbeiten|Edit/);
    expect(pathsInput().value).toBe("<xdgData>/Indie Gmae");
    await press(item("Tiny Farm"), /Bearbeiten|Edit/);
    expect([nameInput().value, pathsInput().value]).toEqual(["Tiny Farm", "<xdgData>/Tiny Farm"]);
    await press(editor(), /Abbrechen|Cancel/);
    expect([nameInput().value, nameInput().readOnly, pathsInput().value]).toEqual(["", false, ""]);
    expect(server.sent).toEqual([]);
  });

  it("removes a game only after a question, and ends its editing", async () => {
    await open("/settings?tab=games");
    await press(item("Indie Gmae"), /Bearbeiten|Edit/);
    await press(item("Tiny Farm"), /Entfernen|Remove/);
    expect(item("Tiny Farm").textContent).toMatch(/Tiny Farm aus den eigenen|Remove Tiny Farm from/);
    await press(item("Tiny Farm"), /Abbrechen|Cancel/);
    expect(server.sent).toEqual([]);
    await press(item("Tiny Farm"), /Entfernen|Remove/);
    await press(item("Tiny Farm"), /Entfernen|Remove/);
    expect(nameInput().value).toBe("Indie Gmae");
    await press(item("Indie Gmae"), /Entfernen|Remove/);
    await press(item("Indie Gmae"), /Entfernen|Remove/);
    expect(server.sent.map((s) => s.method)).toEqual(["DELETE", "DELETE"]);
    expect(nameInput().value).toBe("");
  });

  it("keeps the next game's changes when saving the one before it takes a while", async () => {
    await open("/settings?tab=games");
    await press(item("Indie Gmae"), /Bearbeiten|Edit/);
    server.slow = 2_000;
    await press(editor(), /Für alle PCs speichern|Save for every PC/);
    await press(item("Tiny Farm"), /Bearbeiten|Edit/);
    fireEvent.change(pathsInput(), { target: { value: "<home>/typed" } });
    await wait(3_000);
    expect([nameInput().value, pathsInput().value]).toEqual(["Tiny Farm", "<home>/typed"]);
  });
});
