import { QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { Device } from "@/bindings/Device";
import { createQueryClient } from "@/lib/query-client";
import { AgentFact, UpdateAll } from "./agent-update";

const device = (id: string, more: Partial<Device> = {}) =>
  ({ id, name: id, outdated: true, canUpdate: true, online: true, playing: null, ...more }) as Device;

const open = (devices: Device[]) => {
  const view = (list: Device[]) => (
    <QueryClientProvider client={createQueryClient()}>
      <UpdateAll devices={list} />
    </QueryClientProvider>
  );
  return render(view(devices));
};

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
});

describe("UpdateAll", () => {
  it("updates every agent that can be updated now, and no other", async () => {
    const fetched = vi.fn(async (_: string) => new Response(null, { status: 200 }));
    vi.stubGlobal("fetch", fetched);
    open([
      device("a"),
      device("b"),
      device("current", { outdated: false }),
      device("by-hand", { canUpdate: false }),
      device("offline", { online: false }),
      device("playing", { playing: "Hades II" }),
    ]);
    fireEvent.click(screen.getByRole("button", { name: /^(2 Agents aktualisieren|Update 2 agents)$/ }));
    expect(await screen.findByRole("status")).toBeTruthy();
    expect(fetched.mock.calls.map(([path]) => path)).toEqual([
      "/api/devices/a/update",
      "/api/devices/b/update",
    ]);
  });

  it("is not there for a single one, which has its own button", () => {
    open([device("a"), device("offline", { online: false })]);
    expect(screen.queryByRole("button")).toBeNull();
  });
});

describe("AgentFact", () => {
  it("can be asked to update again: a failure shows only on the PC", async () => {
    const fetched = vi.fn(async (_: string, __?: RequestInit) => new Response("{}", { status: 200 }));
    vi.stubGlobal("fetch", fetched);
    render(
      <QueryClientProvider client={createQueryClient()}>
        <AgentFact device={device("a", { agentVersion: "0.1.2" })} />
      </QueryClientProvider>,
    );
    // The place of the message is there before it, or a screen reader would not read it out.
    expect(screen.getByRole("status").textContent).toBe("");
    const button = screen.getByRole("button", { name: /^(Aktualisieren|Update)$/ });
    fireEvent.click(button);
    await waitFor(() => expect(screen.getByRole("status").textContent).not.toBe(""));
    fireEvent.click(button);
    const updates = () => fetched.mock.calls.filter(([path]) => path === "/api/devices/a/update");
    await waitFor(() => expect(updates()).toHaveLength(2));
  });
});
