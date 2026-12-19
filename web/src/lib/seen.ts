import type { GameDetail } from "@/bindings/GameDetail";
import type { SeenState } from "@/bindings/SeenState";
import { ApiError } from "./api";

/** What a decision on the game's page is based on; the server refuses it once that changed. */
export function seenOf(game: Pick<GameDetail, "head" | "openBranches">): SeenState {
  return { head: game.head, openBranches: game.openBranches };
}

/** The server's words for it, as in `refusals::CHANGED` (crates/protocol/src/refusals.rs). */
export const STATE_CHANGED = "the game's state changed since it was shown; look again";

/** The game moved on after the page showed it: a PC uploaded, or another state arrived. */
export function stateChanged(error: unknown): boolean {
  return error instanceof ApiError && error.status === 409 && error.message === STATE_CHANGED;
}
