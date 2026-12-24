import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { followChanges, live } from "./live";

type Source = { onmessage?: (e: { data: string }) => void; onerror?: () => void; closed: boolean };
const sources: Source[] = [];
const last = () => sources[sources.length - 1] as Source;

const page = { asked: 0, takes: 0, stop: () => {} };

beforeEach(() => {
  vi.useFakeTimers();
  sources.length = 0;
  vi.stubGlobal("EventSource", function (this: Source & { close: () => void }) {
    this.closed = false;
    this.close = () => {
      this.closed = true;
    };
    sources.push(this);
  });
  const client = new QueryClient();
  Object.assign(page, { asked: 0, takes: 0 });
  const observer = new QueryObserver(client, {
    queryKey: ["games"],
    queryFn: async () => {
      page.asked += 1;
      await new Promise((done) => setTimeout(done, page.takes));
      return page.asked;
    },
    ...live(),
  });
  const unsubscribe = observer.subscribe(() => {});
  const unfollow = followChanges(client);
  page.stop = () => {
    unsubscribe();
    unfollow();
  };
});

afterEach(() => {
  page.stop();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);
/** How often the page asked during `ms`, after `event` if there is one. */
async function askedIn(ms: number, event = () => {}) {
  const before = page.asked;
  event();
  await wait(ms);
  return page.asked - before;
}

describe("an open page", () => {
  it("asks every few seconds until the server tells it of changes", async () => {
    await wait(100);
    expect(await askedIn(20_000)).toBe(4);
    last().onmessage?.({ data: "changed" });
    await wait(100);
    expect(await askedIn(30_000)).toBe(0);
    last().onmessage?.({ data: "quiet" });
    expect(await askedIn(1_000)).toBe(0);
    expect(await askedIn(1_000, () => last().onmessage?.({ data: "changed" }))).toBe(1);
  });

  it("goes back to asking when the line is lost, and comes back to it", async () => {
    last().onmessage?.({ data: "changed" });
    await wait(100);
    expect(await askedIn(4_900, () => last().onerror?.())).toBe(1);
    expect(sources).toHaveLength(1);
    await wait(200);
    expect(sources).toHaveLength(2);
    // A line on which nothing comes is no line.
    expect(await askedIn(10_000)).toBe(2);
    await wait(40_000);
    expect(sources[1]?.closed).toBe(true);
    expect(sources).toHaveLength(3);
  });

  it("asks once more when something changed while it was asking", async () => {
    await wait(100);
    page.takes = 3_000;
    last().onmessage?.({ data: "changed" });
    await wait(1_000);
    last().onmessage?.({ data: "changed" });
    last().onmessage?.({ data: "changed" });
    expect(await askedIn(20_000)).toBe(1);
  });
});
