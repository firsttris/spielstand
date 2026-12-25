import { QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Alert } from "@/bindings/Alert";
import type { GameDetail } from "@/bindings/GameDetail";
import type { VersionRow } from "@/bindings/VersionRow";
import { createQueryClient } from "@/lib/query-client";
import { OverwriteAlerts } from "./alerts";

const version = (id: string, parent: string | null) =>
  ({
    meta: { id, parent, mergedFrom: null, createdAt: "2026-12-20T10:00:00Z" },
    deviceName: "Desk",
  }) as VersionRow;

const alert = {
  id: 1,
  game: "G",
  deviceId: "deck",
  deviceName: "Deck",
  lostVersion: "v2",
  lostAt: null,
  headBuildsOnLost: false,
  lostBuildsOnHead: false,
};
const playedOn = { alerts: [{ ...alert, headBuildsOnLost: true } as Alert] };

/** The Deck lost `v2`. */
const game = (head: string, versions: VersionRow[], more: Partial<GameDetail> = {}) =>
  ({
    id: "G",
    head,
    versions,
    mode: "sync",
    conflict: false,
    openBranches: [],
    alerts: [alert as Alert],
    ...more,
  }) as GameDetail;

const server = { sent: [] as { version: string }[], refuses: false };

beforeEach(() => {
  Object.assign(server, { sent: [], refuses: false });
  vi.stubGlobal("fetch", async (_: string, init: RequestInit) => {
    server.sent.push(JSON.parse(String(init.body)));
    return new Response("", { status: server.refuses ? 502 : 200 });
  });
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

const show = (shown: GameDetail) =>
  render(
    <QueryClientProvider client={createQueryClient()}>
      <OverwriteAlerts game={shown} devices={[]} onStateChanged={() => {}} />
    </QueryClientProvider>,
  );

const button = (name: RegExp) => screen.getByRole<HTMLButtonElement>("button", { name });
const click = (name: RegExp) =>
  act(async () => {
    fireEvent.click(button(name));
    await new Promise((done) => setTimeout(done, 20));
  });

const bringBack = /Neueren Stand auf Deck zurückholen|Bring the newer state back to Deck/;
const loadCurrent = /Aktuellen Stand auf Deck laden|Load the current state on Deck/;
const everyPc = /Alle PCs spielen danach|Every PC continues/;
const replaced = /nicht mehr der aktuelle|no longer the current/;

it("offers the current state once another PC played on from the lost one", async () => {
  show(game("v3", [version("v3", "v2"), version("v2", "v1"), version("v1", null)], playedOn));
  expect(screen.queryByText(everyPc)).toBeNull();
  await click(loadCurrent);
  expect(server.sent.map((s) => s.version)).toEqual(["v3"]);
});

it("asks before the lost state takes the place of one that does not build on it", async () => {
  show(
    game("v3", [version("v3", "v1"), version("v2", "v1"), version("v1", null)], {
      conflict: true,
      openBranches: ["v2"],
    }),
  );
  expect(screen.getByText(everyPc)).toBeTruthy();
  await click(bringBack);
  expect(server.sent).toEqual([]);
  expect(screen.getByText(replaced).textContent).toMatch(/Konflikt|conflict/);
  await click(/Abbrechen|Cancel/);
  expect(server.sent).toEqual([]);
  await click(bringBack);
  await click(bringBack);
  expect(server.sent.map((s) => s.version)).toEqual(["v2"]);
});

it("says nothing of other PCs in back-up-only mode, but still asks", async () => {
  show(game("v3", [version("v3", "v1"), version("v2", "v1")], { mode: "backup" }));
  expect(screen.queryByText(everyPc)).toBeNull();
  await click(bringBack);
  expect(screen.getByText(replaced)).toBeTruthy();
});

it("can be tried again, after a success as well as a failure", async () => {
  show(game("v2", [version("v2", null)], playedOn));
  await click(bringBack);
  expect(screen.getByText(/An Deck geschickt|Sent to Deck/)).toBeTruthy();
  server.refuses = true;
  await click(bringBack);
  expect(button(bringBack).disabled).toBe(false);
  await click(bringBack);
  expect(server.sent).toHaveLength(3);
});
