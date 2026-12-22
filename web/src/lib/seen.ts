import type { GameDetail } from "@/bindings/GameDetail";
import type { SeenState } from "@/bindings/SeenState";
import { hasCode } from "./errors";

/** What a decision on the game's page is based on; the server refuses it once that changed. */
export function seenOf(game: Pick<GameDetail, "head" | "openBranches">): SeenState {
  return { head: game.head, openBranches: game.openBranches };
}

/** The game moved on after the page showed it: a PC uploaded, or another state arrived. */
export function stateChanged(error: unknown): boolean {
  return hasCode(error, "stateChanged");
}

/** An error to show where it happened; a changed state is said once, at the top of the page. */
export function otherError(error: unknown): unknown {
  return stateChanged(error) ? null : error;
}
