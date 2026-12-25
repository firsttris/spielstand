import { QueryClientProvider } from "@tanstack/react-query";
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createQueryClient } from "@/lib/query-client";
import { Route } from "@/routes/games.$gameId";

/** The game page and the list it links to, without the shell and its own requests. */
function gamePages(at: string) {
  const root = createRootRoute();
  const games = createRoute({ getParentRoute: () => root, path: "/games" });
  const page = Route.update({
    id: "/games/$gameId",
    path: "/games/$gameId",
    getParentRoute: () => root,
  } as never);
  return createRouter({
    routeTree: root.addChildren([games, page as never]),
    history: createMemoryHistory({ initialEntries: [at] }),
  });
}

const file = (path: string, sha256 = path) => ({ path, size: 1, sha256 });

const version = (id: string, isHead: boolean, files = [file(`<home>/${id}`)], onDevices: string[] = []) => ({
  meta: {
    id,
    game: "G",
    device: "a",
    parent: null,
    createdAt: `2026-12-20T${id.slice(1).padStart(2, "0")}:00:00Z`,
    trigger: "manual",
    sessionSeconds: null,
    files,
    blobSize: 1,
    contentHash: id,
  },
  deviceName: "PC",
  isHead,
  isBranch: false,
  pinned: false,
  label: null,
  onDevices,
});

/** Each PC as the server lists it, holding the version that names it. */
const locations = (versions: ReturnType<typeof version>[]) =>
  versions.flatMap((v) =>
    v.onDevices.map((name) => location(name, { version: v.meta.id, isCurrent: v.isHead })),
  );
const location = (name: string, more: object = {}) => ({
  deviceId: `id-${name}`,
  deviceName: name,
  online: true,
  version: null,
  isCurrent: false,
  report: null,
  ...more,
});

const game = (versions: ReturnType<typeof version>[], more: object = {}) => ({
  id: "G",
  title: null,
  head: versions.find((v) => v.isHead)?.meta.id ?? null,
  versions,
  conflict: false,
  playingOn: null,
  mode: "backup",
  modeIsDefault: false,
  locations: locations(versions),
  alerts: [],
  openBranches: [],
  conflictView: null,
  cover: null,
  coverOrigin: "none",
  ...more,
});

const pc = (name: string, more: object = {}) => ({
  id: `id-${name}`,
  name,
  online: true,
  playing: null,
  ...more,
});
const off = { online: false };

/** What the stubbed server answers, what the page sent to it and whose files it asked for. */
const server: {
  game: Partial<ReturnType<typeof game>>;
  devices: object[];
  sent: { url: string; body: Record<string, unknown> }[];
  asked: string[];
  filesDown: boolean;
} = { game: {}, devices: [], sent: [], asked: [], filesDown: false };

/** Like the real server: the game comes with the number of files, each list on its own. */
const detail = () => ({
  ...server.game,
  versions: server.game.versions?.map((v) => ({
    ...v,
    meta: { ...v.meta, files: [] },
    fileCount: v.meta.files.length,
  })),
});
function files(id: string) {
  server.asked.push(id);
  if (server.filesDown) throw new TypeError("Failed to fetch");
  return json(server.game.versions?.find((v) => v.meta.id === id)?.meta.files);
}

const json = (body: unknown) =>
  new Response(JSON.stringify(body), { headers: { "content-type": "application/json" } });

beforeEach(() => {
  vi.useFakeTimers();
  Object.assign(server, { sent: [], asked: [], filesDown: false });
  vi.stubGlobal("fetch", async (url: string, init: RequestInit) => {
    if (init.method !== "GET") {
      server.sent.push({ url, body: JSON.parse(String(init.body)) });
      return new Response("");
    }
    if (url.startsWith("/api/games/")) return json(detail());
    const id = /^\/api\/versions\/(.+)\/files$/.exec(url)?.[1];
    if (id) return files(id);
    if (url === "/api/devices") return json(server.devices);
    return json({ enabled: false, key: "none", defaultMode: "sync" });
  });
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));

/** The page asks again every five seconds. */
const nextPoll = () => wait(6_000);

async function open() {
  const router = gamePages("/games/G");
  await router.load();
  const client = createQueryClient();
  render(
    <QueryClientProvider client={client}>
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
  await wait(50);
  return async (to: string) => {
    await act(async () => router.history.push(to));
    await wait(50);
  };
}

const loadButton = () =>
  screen.getByRole<HTMLButtonElement>("button", { name: /^(Diese Version laden|Load this version)$/ });
const target = () => screen.getByRole("combobox", { name: /Ziel-PC|Target PC/ });
const nameInput = () => screen.getByLabelText<HTMLInputElement>(/Name dieser Version|Name of this version/);

async function click(element: HTMLElement) {
  fireEvent.click(element);
  await wait(50);
}

async function chooseTarget(name: string) {
  // jsdom has no layout, which Radix' pointer handling and scrolling need; the keyboard works.
  Element.prototype.scrollIntoView = () => {};
  fireEvent.keyDown(target(), { key: "Enter" });
  await wait(50);
  fireEvent.keyDown(screen.getByRole("option", { name: new RegExp(name) }), { key: "Enter" });
  await wait(50);
}

const versionRow = (n: number) =>
  within(screen.getByRole("list", { name: /Versionen|Versions/ })).getAllByRole("button")[n] as HTMLElement;

describe("the shown version", () => {
  it("stays when a PC uploads a new one, with what was typed", async () => {
    server.game = game([version("v2", true), version("v1", false)]);
    server.devices = [pc("Desk")];
    await open();
    fireEvent.change(nameInput(), { target: { value: "boss" } });
    server.game = game([version("v3", true), version("v2", false), version("v1", false)]);
    await nextPoll();
    expect(nameInput().value).toBe("boss");
    await click(loadButton());
    expect(server.sent[0]?.body.version).toBe("v1");
  });

  it("stays when it was the only one", async () => {
    server.game = game([version("v1", true)]);
    server.devices = [pc("Desk")];
    await open();
    server.game = game([version("v3", true), version("v2", false), version("v1", false)]);
    await nextPoll();
    await click(loadButton());
    expect(server.sent[0]?.body.version).toBe("v1");
  });

  it("is chosen anew only when it is gone, and then stays again", async () => {
    server.game = game([version("v3", true), version("v2", false)]);
    server.devices = [pc("Desk")];
    await open();
    server.game = game([version("v3", true), version("v1", false)]);
    await nextPoll();
    server.game = game([version("v4", true), version("v3", false), version("v1", false)]);
    await nextPoll();
    await click(loadButton());
    expect(server.sent[0]?.body.version).toBe("v1");
  });
});

describe("the target PC", () => {
  const versions = [version("v2", true), version("v1", false)];

  it("stays when a PC paired earlier comes online", async () => {
    server.game = game(versions);
    server.devices = [pc("Desk", off), pc("Deck")];
    await open();
    server.devices = [pc("Desk"), pc("Deck")];
    await nextPoll();
    expect(target().textContent).toContain("Deck");
    await click(loadButton());
    expect(server.sent[0]?.body.device).toBe("id-Deck");
  });

  it("is shown as offline and not replaced when its connection drops", async () => {
    server.game = game(versions);
    server.devices = [pc("Desk"), pc("Deck")];
    await open();
    await chooseTarget("Deck");
    server.devices = [pc("Desk"), pc("Deck", off)];
    await nextPoll();
    expect(target().textContent).toMatch(/Deck.*offline/i);
    expect(loadButton().disabled).toBe(true);
    expect(screen.getByText(/Deck ist nicht verbunden|Deck is not connected/)).toBeTruthy();
    server.devices = [pc("Desk"), pc("Deck")];
    await nextPoll();
    await click(loadButton());
    expect(server.sent[0]?.body.device).toBe("id-Deck");
  });

  it("stays shown as offline when no other PC is connected", async () => {
    server.game = game(versions);
    server.devices = [pc("Deck")];
    await open();
    server.devices = [pc("Deck", off)];
    await nextPoll();
    expect(target().textContent).toMatch(/Deck.*offline/i);
    expect(loadButton().disabled).toBe(true);
  });

  it("has to be chosen again when it was removed", async () => {
    server.game = game(versions);
    server.devices = [pc("Desk"), pc("Deck")];
    await open();
    await chooseTarget("Deck");
    server.devices = [pc("Desk")];
    await nextPoll();
    expect(target().textContent).toMatch(/PC wählen|Choose a PC/);
    expect(loadButton().disabled).toBe(true);
  });

  it("stays when another version is chosen", async () => {
    server.game = game(versions);
    server.devices = [pc("Desk"), pc("Deck")];
    await open();
    await chooseTarget("Deck");
    await click(versionRow(0));
    expect(target().textContent).toContain("Deck");
    await click(loadButton());
    expect(server.sent[0]?.body).toMatchObject({ device: "id-Deck", version: "v2" });
  });

  it("is one that is connected now, not one that was when the devices were last read", async () => {
    server.game = game(versions);
    server.devices = [pc("Desk"), pc("Deck")];
    const navigate = await open();
    await navigate("/games");
    server.devices = [pc("Desk", off), pc("Deck")];
    await wait(60_000);
    await navigate("/games/G");
    await wait(50);
    expect(target().textContent).toContain("Deck");
    expect(loadButton().disabled).toBe(false);
  });

  it("does not change where a version was sent", async () => {
    server.game = game(versions);
    server.devices = [pc("Desk"), pc("Deck")];
    await open();
    await click(loadButton());
    expect(screen.getByText(/(An|Sent to) Desk/)).toBeTruthy();
    await chooseTarget("Deck");
    expect(target().textContent).toContain("Deck");
    expect(screen.getByText(/(An|Sent to) Desk/)).toBeTruthy();
  });
});

describe("a PC that plays the game", () => {
  const versions = [version("v2", true), version("v1", false)];
  const running = /Auf Deck läuft das Spiel gerade|The game is running on Deck/;

  it("gets no version until the game is closed", async () => {
    server.game = game(versions);
    server.devices = [pc("Deck", { playing: "G" })];
    await open();
    expect(loadButton().disabled).toBe(true);
    expect(screen.getByText(running)).toBeTruthy();
    server.devices = [pc("Deck", { playing: "Another game" })];
    await nextPoll();
    expect(loadButton().disabled).toBe(false);
    expect(screen.queryByText(running)).toBeNull();
  });

  it("gets no overwritten state back until the game is closed", async () => {
    const alert = {
      id: 1,
      game: "G",
      deviceId: "id-Deck",
      deviceName: "Deck",
      lostVersion: "v2",
      lostAt: null,
      headBuildsOnLost: false,
      lostBuildsOnHead: true,
    };
    server.game = game(versions, { alerts: [alert] });
    server.devices = [pc("Desk"), pc("Deck", { playing: "G" })];
    await open();
    const restore = () =>
      screen.getByRole<HTMLButtonElement>("button", { name: /Neueren Stand auf Deck|Bring the newer state/ });
    expect(restore().disabled).toBe(true);
    expect(screen.getByText(running)).toBeTruthy();
    server.devices = [pc("Desk"), pc("Deck")];
    await nextPoll();
    await click(restore());
    expect(server.sent[0]?.body).toMatchObject({ device: "id-Deck", version: "v2" });
  });
});

it("another game's page starts with its own version and PC", async () => {
  server.game = game([version("v2", true), version("v1", false)]);
  server.devices = [pc("Desk"), pc("Deck")];
  const navigate = await open();
  await chooseTarget("Deck");
  server.game = game([version("v8", true), version("v7", false)], { id: "H" });
  await navigate("/games/H");
  expect(target().textContent).toContain("Desk");
  await click(loadButton());
  expect(server.sent[0]).toMatchObject({
    url: "/api/games/H/restore",
    body: { version: "v7", device: "id-Desk" },
  });
});

describe("what loading does to the files", () => {
  const unchanged = Array.from({ length: 300 }, (_, i) => file(`<home>/same-${i}`));

  it("lists the changed files and folds the unchanged ones into one line", async () => {
    server.game = game([
      version("v2", true, [...unchanged, file("<home>/slot", "new")], ["Desk"]),
      version("v1", false, [...unchanged, file("<home>/slot", "old")]),
    ]);
    server.devices = [pc("Desk")];
    await open();
    const same = screen.getByText(/300 (Dateien bleiben gleich|files stay the same)/);
    const folded = same.closest("details");
    expect(folded?.open).toBe(false);
    expect(folded?.contains(screen.getByTitle("<home>/same-7"))).toBe(true);
    expect(folded?.contains(screen.getByTitle("<home>/slot"))).toBe(false);
  });

  const nothingKnown = /Welcher Stand auf Desk liegt|Which state Desk has/;
  const report = (more: object) => ({ report: { location: null, problem: null, absent: false, ...more } });

  it("adds every file on a PC without a save", async () => {
    server.game = game([version("v2", true, [file("a")]), version("v1", false, [file("a")])], {
      locations: [location("Desk")],
    });
    server.devices = [pc("Desk")];
    await open();
    expect(screen.queryByText(/bleibt gleich|stays the same/)).toBeNull();
    expect(screen.getByTitle("a").closest("li")?.textContent).toMatch(/neu|new|added/i);
    expect(screen.queryByText(nothingKnown)).toBeNull();
  });

  it.each([
    ["a save that was never synced", report({ location: "/home/t/saves" })],
    ["a problem with its save", report({ problem: { kind: "backupFailed", message: "locked" } })],
  ])("is unknown on a PC with %s", async (_, more) => {
    server.game = game([version("v2", true, [file("a")]), version("v1", false, [file("a")])], {
      locations: [location("Desk", more)],
    });
    server.devices = [pc("Desk")];
    await open();
    expect(screen.getByText(nothingKnown)).toBeTruthy();
    expect(screen.queryByTitle("a")).toBeNull();
  });

  it("compares with the current state while no PC is chosen", async () => {
    server.game = game([version("v2", true, [file("a")]), version("v1", false, [file("a")])]);
    server.devices = [];
    await open();
    expect(screen.getByText(/bleibt gleich|stays the same/)).toBeTruthy();
  });

  it("says so when nothing changes", async () => {
    server.game = game([version("v2", true, [file("a")], ["Desk"]), version("v1", false, [file("a")])]);
    server.devices = [pc("Desk")];
    await open();
    expect(screen.getByText(/1 (Datei bleibt gleich|file stays the same)/)).toBeTruthy();
  });

  it("asks once for the files of the two compared versions only", async () => {
    server.game = game([
      version("v3", true, [file("a", "3")], ["Desk"]),
      version("v2", false, [file("a", "2"), file("b")]),
      version("v1", false, [file("a", "1"), file("b"), file("c")]),
    ]);
    server.devices = [pc("Desk")];
    await open();
    await nextPoll();
    expect(server.asked.sort()).toEqual(["v2", "v3"]);
    expect(versionRow(2).textContent).toMatch(/3 (Dateien|files)/);
    await click(versionRow(2));
    expect(server.asked).toEqual(["v2", "v3", "v1"]);
    expect(screen.getByTitle("c")).toBeTruthy();
  });

  it("claims nothing about the files until both lists are there", async () => {
    server.game = game([version("v2", true, [file("a")], ["Desk"]), version("v1", false, [file("a")])]);
    server.devices = [pc("Desk")];
    server.filesDown = true;
    await open();
    await nextPoll();
    expect(screen.queryByText(/bleibt gleich|stays the same/)).toBeNull();
    expect(screen.getByText(/ließ sich nicht laden|Could not load/)).toBeTruthy();
    server.filesDown = false;
    await wait(12_000);
    expect(screen.getByText(/bleibt gleich|stays the same/)).toBeTruthy();
    expect(screen.queryByText(/ließ sich nicht laden|Could not load/)).toBeNull();
  });

  // The server rewrites file lists when it starts (server/src/home_paths.rs): the version keeps
  // its id and gets a new content hash.
  it("compares the lists as the server has them after it rewrote their paths", async () => {
    const saved = (path: string, hash: string) => {
      const [v2, v1] = [
        version("v2", true, [file(path, "s")], ["Desk"]),
        version("v1", false, [file(path, "s")]),
      ];
      return game([v2, v1].map((v) => ({ ...v, meta: { ...v.meta, contentHash: hash } })));
    };
    server.game = saved("/var/home/ann/slot", "old");
    server.devices = [pc("Desk")];
    await open();
    expect(screen.getByTitle("/var/home/ann/slot")).toBeTruthy();
    server.game = saved("<home>/slot", "new");
    await nextPoll();
    expect(screen.queryByTitle("/var/home/ann/slot")).toBeNull();
    expect(screen.getByTitle("<home>/slot")).toBeTruthy();
  });

  it("keeps the unfolded unchanged files open when another PC uploads", async () => {
    const saved = (id: string, isHead: boolean) =>
      version(id, isHead, [file("a"), file("b", id)], isHead ? ["Desk"] : []);
    const folded = () => screen.getByText(/1 (Datei bleibt gleich|file stays the same)/).closest("details");
    server.game = game([saved("v2", true), saved("v1", false)]);
    server.devices = [pc("Desk")];
    await open();
    await act(async () => {
      folded()?.setAttribute("open", "");
      await vi.advanceTimersByTimeAsync(100);
    });
    server.game = game([saved("v3", true), saved("v2", false), saved("v1", false)]);
    await nextPoll();
    expect(server.asked).toContain("v3");
    expect(folded()?.open).toBe(true);
  });
});
