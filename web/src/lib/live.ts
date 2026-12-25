import type { QueryClient } from "@tanstack/react-query";

/** What the server's changes concern; the rest is loaded once. */
const CHANGING = new Set(["overview", "games", "game", "devices", "activity", "customGames", "pairCode"]);
/** How often a page still asks while the server tells it of changes: for what it may not notice. */
const BESIDE = 60_000;
/** The server says something every 20 seconds; after more than two silences the line is dead. */
const SILENCE = 45_000;
const COME_BACK = 5_000;

const line = { up: false };

/** For a query whose answer changes on its own: asked again when the server says so, and every
 * `every` milliseconds only while the server cannot (an older one, a proxy that holds it back). */
export const live = (every = 5_000) => ({
  refetchInterval: () => (line.up ? BESIDE : every),
});

/** Asks again for everything shown, one round after the other: a change during a round starts
 * another one, as its answers may be from before. */
function refresher(client: QueryClient) {
  const round = { running: false, again: false };
  return async () => {
    round.again = true;
    if (round.running) return;
    round.running = true;
    while (round.again) {
      round.again = false;
      await client.invalidateQueries({ predicate: (q) => CHANGING.has(String(q.queryKey[0])) });
    }
    round.running = false;
  };
}

/** Follows the server's changes until the returned function is called. Only while the page is
 * seen: over HTTP/1.1 a browser has six connections to a server, for all its tabs. */
export function followChanges(client: QueryClient): () => void {
  if (typeof EventSource === "undefined") return () => {};
  const refresh = refresher(client);
  const now: { source?: EventSource; timer?: ReturnType<typeof setTimeout> } = {};

  const close = () => {
    clearTimeout(now.timer);
    now.source?.close();
    now.source = undefined;
    line.up = false;
  };
  const lost = () => {
    const wasUp = line.up;
    close();
    now.timer = setTimeout(open, COME_BACK);
    // With this round the queries go back to asking on their own.
    if (wasUp) void refresh();
  };
  const open = () => {
    close();
    const source = new EventSource("/api/changes");
    now.source = source;
    now.timer = setTimeout(lost, SILENCE);
    source.onmessage = ({ data }) => {
      clearTimeout(now.timer);
      now.timer = setTimeout(lost, SILENCE);
      line.up = true;
      if (data === "changed") void refresh();
    };
    source.onerror = lost;
  };
  const look = () => (document.hidden ? close() : open());

  document.addEventListener("visibilitychange", look);
  look();
  return () => {
    document.removeEventListener("visibilitychange", look);
    close();
  };
}
