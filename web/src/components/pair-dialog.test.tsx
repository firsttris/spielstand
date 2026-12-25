import { QueryClientProvider } from "@tanstack/react-query";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { createQueryClient } from "@/lib/query-client";
import { PairDialog } from "./pair-dialog";

/** The server: how many codes it gave out, and which device used which one. */
const server = { codes: 0, paired: {} as Record<string, string> };

const answer = (url: string, method: string) => {
  if (method === "POST") {
    server.codes += 1;
    return { code: `C${server.codes}`, command: "install", updateCommand: "update" };
  }
  if (url === "/api/devices") return [{ id: "deck", name: "Deck" }];
  return { paired: server.paired[url.replace("/api/pair-codes/", "")] ?? null };
};

beforeEach(() => {
  vi.useFakeTimers();
  Object.assign(server, { codes: 0, paired: {} });
  vi.stubGlobal(
    "fetch",
    async (url: string, { method = "GET" }: RequestInit) =>
      new Response(JSON.stringify(answer(url, method)), { headers: { "content-type": "application/json" } }),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const wait = (ms: number) => act(async () => void (await vi.advanceTimersByTimeAsync(ms)));
const said = () => screen.getByRole("status").textContent;
const waiting = /Warte auf|Waiting for/;

async function click(name: string | RegExp) {
  fireEvent.click(screen.getByRole("button", { name }));
  await wait(50);
}

function show() {
  render(
    <QueryClientProvider client={createQueryClient()}>
      <PairDialog>
        <button type="button">open</button>
      </PairDialog>
    </QueryClientProvider>,
  );
}

it("does not take a device that was there before for the new one", async () => {
  show();
  // At once, before the page knows any device.
  await click("open");
  await wait(5_000);
  expect(said()).toMatch(waiting);
});

it("sees a PC that was paired before pair again, and waits anew the next time", async () => {
  show();
  await wait(100);
  await click("open");
  server.paired.C1 = "Deck";
  await wait(3_000);
  expect(said()).toMatch(/Deck (ist gekoppelt|is paired)/);
  await click(/Schließen|Close/);
  await click("open");
  expect(server.codes).toBe(2);
  expect(said()).toMatch(waiting);
});
