import { onlineManager, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory, createRouter, RouterProvider } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createQueryClient } from "@/lib/query-client";
import { routeTree } from "./routeTree.gen";

// The whole app against a stubbed server: what a person sees when it is away or refuses.

const at = "2026-12-20T10:00:00Z";
const version = {
  meta: {
    id: "v1",
    game: "G",
    device: "a",
    parent: null,
    createdAt: at,
    trigger: "manual",
    sessionSeconds: null,
    files: [],
    blobSize: 1,
    contentHash: "c",
  },
  fileCount: 0,
  deviceName: "Desk",
  isHead: true,
  isBranch: false,
  pinned: false,
  label: null,
  onDevices: [],
};
const alert = {
  id: 1,
  game: "G",
  deviceId: "d",
  deviceName: "Desk",
  lostVersion: "v1",
  lostAt: at,
  headBuildsOnLost: true,
  lostBuildsOnHead: true,
};
const game = {
  id: "G",
  title: null,
  head: "v1",
  versions: [version],
  conflict: false,
  playingOn: null,
  mode: "sync",
  modeIsDefault: false,
  locations: [],
  alerts: [alert],
  openBranches: [],
  conflictView: null,
  cover: null,
  coverOrigin: "none",
};
const overview = {
  devices: 0,
  devicesOnline: 0,
  games: 1,
  versions: 1,
  hidden: false,
  bytes: 1,
  version: "1.0.0",
  updateCommand: "update",
  mirror: { enabled: false, remote: null, pending: 0, lastOk: null, lastError: null },
};
const answers: Record<string, unknown> = {
  "/api/session": { setupRequired: false, loggedIn: true },
  "/api/overview": overview,
  "/api/games": [],
  "/api/games/G": game,
  "/api/versions/v1/files": [],
  "/api/devices": [],
  "/api/settings": { defaultMode: "sync" },
  "/api/settings/steamgriddb": { key: "none", enabled: true, rejected: false },
  "/api/custom-games": [],
};

type Answer = () => Response;
const json = (body: unknown, status = 200) =>
  new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
const refusal = (status: number, code: string) => () => json({ error: `text of ${code}`, code }, status);
const down: Answer = () => {
  throw new TypeError("Failed to fetch");
};

/** `answer` replaces what the server says to reading; writes are refused with an internal error. */
const server: { answer: ((path: string) => Response | undefined) | undefined } = { answer: undefined };

beforeEach(() => {
  vi.useFakeTimers();
  server.answer = undefined;
  vi.stubGlobal("scrollTo", () => {});
  Element.prototype.scrollIntoView = () => {};
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    if (init.method !== "GET") return refusal(500, "internal")();
    const path = url.split("?")[0] ?? url;
    return server.answer?.(path) ?? json(answers[path] ?? []);
  });
});

afterEach(() => {
  cleanup();
  onlineManager.setOnline(true);
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

async function open(path: string) {
  const queryClient = createQueryClient();
  const router = createRouter({
    routeTree,
    context: { queryClient },
    history: createMemoryHistory({ initialEntries: [path] }),
  });
  await router.load();
  render(
    <QueryClientProvider client={queryClient}>
      <RouterProvider router={router} />
    </QueryClientProvider>,
  );
  await wait(100);
  return router;
}

const trouble = () => screen.queryByText(/zuletzt geladenen Stand|state loaded last/);
const missing = () => screen.queryByText(/Dieses Spiel gibt es|This game does not exist/);
const nameInput = () => screen.getByLabelText<HTMLInputElement>(/Name dieser Version|Name of this version/);
const button = (name: RegExp) => screen.getByRole("button", { name });
const internal = /Auf dem Server ist ein Fehler aufgetreten|Something went wrong on the server/;

describe("a server that does not answer", () => {
  it.each([
    ["is down", down],
    ["reports an error", refusal(500, "internal")],
    ["restarts behind a proxy", () => new Response("404 page not found", { status: 404 })],
  ])("keeps the game page and what was typed when it %s", async (_, answer) => {
    await open("/games/G");
    fireEvent.change(nameInput(), { target: { value: "boss" } });
    server.answer = answer;
    await wait(20_000);
    expect(screen.getByRole("heading", { level: 1, name: "G" })).toBeTruthy();
    expect(nameInput().value).toBe("boss");
    expect(trouble()).not.toBeNull();
    server.answer = undefined;
    await wait(12_000);
    expect(trouble()).toBeNull();
    expect(nameInput().value).toBe("boss");
  });

  it("is noticed also when the browser believes to be offline", async () => {
    await open("/games/G");
    server.answer = down;
    act(() => onlineManager.setOnline(false));
    await wait(12_000);
    expect(trouble()).not.toBeNull();
  });

  it.each(["/", "/games", "/games/G", "/devices", "/activity", "/settings"])(
    "is said on %s when nothing could be loaded, until it is back",
    async (path) => {
      server.answer = (p) => (p === "/api/session" ? undefined : down());
      await open(path);
      await wait(3_000);
      // Steady, also while it asks again.
      for (const _ of Array.from({ length: 12 })) {
        expect(trouble()).not.toBeNull();
        await wait(700);
      }
      expect(missing()).toBeNull();
      server.answer = undefined;
      await wait(12_000);
      expect(trouble()).toBeNull();
      expect(document.querySelector("main .animate-pulse")).toBeNull();
    },
  );

  it("does not look like being logged out", async () => {
    server.answer = down;
    const router = await open("/games");
    await wait(3_000);
    expect(router.state.location.pathname).toBe("/games");
    expect(screen.getByText(/versucht es weiter|keeps trying/)).toBeTruthy();
    server.answer = undefined;
    await wait(6_000);
    expect(screen.getByRole("heading", { level: 1 }).textContent).toMatch(/Spiele|Games/);
  });

  it("does not claim that no mirror is set up", async () => {
    server.answer = (p) => (p === "/api/overview" ? down() : undefined);
    await open("/settings?tab=data");
    await wait(3_000);
    const none = /Kein Spiegel eingerichtet|No mirror set up/;
    expect(screen.queryByText(none)).toBeNull();
    server.answer = undefined;
    await wait(12_000);
    expect(screen.getByText(none)).toBeTruthy();
  });
});

describe("a game the server does not know", () => {
  it("is said to be missing, and shown once it exists", async () => {
    server.answer = (p) => (p === "/api/games/G" ? refusal(404, "notFound")() : undefined);
    await open("/games/G");
    for (const _ of Array.from({ length: 12 })) {
      expect(missing()).not.toBeNull();
      await wait(700);
    }
    expect(trouble()).toBeNull();
    server.answer = undefined;
    await wait(6_000);
    expect(screen.getByRole("heading", { level: 1, name: "G" })).toBeTruthy();
  });

  it("does not take away a page already shown", async () => {
    await open("/games/G");
    fireEvent.change(nameInput(), { target: { value: "boss" } });
    server.answer = (p) => (p === "/api/games/G" ? refusal(404, "notFound")() : undefined);
    await wait(12_000);
    expect(nameInput().value).toBe("boss");
    expect(trouble()).not.toBeNull();
  });
});

// A proxy with a login of its own (basic auth, a single sign-on) whose session ended: that says
// nothing about the session here, and the login page here does not help.
it("a proxy's own 401 is a server that does not answer, not an ended session", async () => {
  const router = await open("/games/G");
  const asked: string[] = [];
  server.answer = (p) => {
    asked.push(p);
    return new Response("401 Authorization Required", { status: 401 });
  };
  await wait(20_000);
  expect(router.state.location.pathname).toBe("/games/G");
  expect(trouble()).not.toBeNull();
  expect(asked).not.toContain("/api/session");
});

it("an ended session leads to the login", async () => {
  const router = await open("/games/G");
  server.answer = (p) =>
    p === "/api/session" ? json({ setupRequired: false, loggedIn: false }) : refusal(401, "unauthorized")();
  await wait(6_000);
  expect(router.state.location.pathname).toBe("/login");
  // The login page is a file of its own, whose loading the fake clock does not move.
  vi.useRealTimers();
  expect(await screen.findByLabelText(/Passwort|Password/)).toBeTruthy();
});

async function choose(name: RegExp, option: RegExp) {
  fireEvent.keyDown(screen.getByRole("combobox", { name }), { key: "Enter" });
  await wait(50);
  fireEvent.keyDown(screen.getByRole("option", { name: option }), { key: "Enter" });
  await wait(50);
}

describe("a change that failed says so", () => {
  const press = (name: RegExp) => async () => void fireEvent.click(button(name));
  // The sidebar's; on a phone the one below the page takes its place, by the style sheet alone.
  const logOut = async () =>
    void fireEvent.click(
      within(screen.getByRole("complementary")).getByRole("button", {
        name: /^(Abmelden|Log out|Sign out)$/,
      }),
    );
  it.each([
    ["naming a version", "/games/G", press(/^(Speichern|Save)$/)],
    ["keeping a version", "/games/G", press(/^(Behalten|Keep)$/)],
    ["dismissing an alert", "/games/G", press(/^(Ausblenden|Dismiss)$/)],
    [
      "a game's mode",
      "/games/G",
      async () => {
        await press(/^(Spiel einstellen|Game settings)$/)();
        await choose(/^(Modus|Mode)$/, /^(Nur sichern|Back up only)$/);
      },
    ],
    ["the default mode", "/settings", () => choose(/Standardmodus|Default mode/, /Nur sichern|Back up only/)],
    ["a pairing code", "/devices", press(/^(Gerät hinzufügen|Add device)$/)],
    ["logging out", "/games", logOut],
  ])("%s", async (_, path, change) => {
    await open(path);
    expect(screen.queryByText(internal)).toBeNull();
    await change();
    await wait(100);
    expect(within(document.body).getAllByText(internal)).toHaveLength(1);
  });
});
