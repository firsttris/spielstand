import type { GameLocation } from "@/bindings/GameLocation";
import type { GameProblem } from "@/bindings/GameProblem";

/** How one device stands for a game. `diverged`: it holds one of the states an open conflict asks about. */
export type Standing = "current" | "behind" | "diverged" | "none" | "unknown";

/** What the web UI asks of the person for one device, if anything. */
export type Need =
  | { kind: "nothing" }
  /** The game is not there: nothing to do, but its prefix or emulator can be named if it is. */
  | { kind: "absent"; choose: "prefix" | "emulator" | null; candidates: string[] }
  /** A custom game this device proposed: only backed up there until it is taken over. */
  | { kind: "proposed" }
  /** Another program still syncs the saves: Spielstand only backs up there for now. */
  | { kind: "foreignSync"; tool: string; folder: string }
  | { kind: "choosePrefix"; candidates: string[] }
  /** Several emulators, or profiles of one, hold a Switch game's save; the candidates are their save folders. */
  | { kind: "chooseEmulator"; candidates: string[] }
  /** Ryujinx only uses saves it created: the game has to be started there once. */
  | { kind: "startInEmulator"; emulator: string }
  | { kind: "failed"; message: string }
  | { kind: "backupFailed"; message: string }
  /** The game's prefix (on a drive that is not there?) or, below a Steam library, its folder. */
  | { kind: "placeMissing"; place: string; isPrefix: boolean }
  /** The same save in several places with different contents. */
  | { kind: "severalPlaces"; candidates: string[] };

export type LocationView = {
  standing: Standing;
  need: Need;
  /** The device follows "Nur sichern" although the game is set to sync. */
  backupOnly: boolean;
};

/** What a problem asks of the person. */
function needOf(problem: GameProblem): Need {
  switch (problem.kind) {
    case "noPrefix":
      return { kind: "choosePrefix", candidates: [] };
    case "severalPrefixes":
      return { kind: "choosePrefix", candidates: problem.candidates };
    case "severalEmulators":
      return { kind: "chooseEmulator", candidates: problem.candidates };
    case "placeMissing":
      return { kind: "placeMissing", place: problem.place, isPrefix: problem.place.startsWith("/") };
    default:
      return problem;
  }
}

/** What can be named for a game the device did not find. */
function absentNeed(problem: GameProblem): Need {
  switch (problem.kind) {
    case "noPrefix":
      return { kind: "absent", choose: "prefix", candidates: [] };
    case "severalEmulators":
      return { kind: "absent", choose: "emulator", candidates: problem.candidates };
    default:
      return { kind: "absent", choose: null, candidates: [] };
  }
}

/** Pure: everything the device row shows, from what the server knows about the device.
 * `branches` are the open conflict's other states: as long as there are any, the current one is
 * only one of the choices too. */
export function viewLocation(
  location: GameLocation,
  branches: ReadonlySet<string> = new Set(),
): LocationView {
  const report = location.report;
  const standing: Standing = location.isCurrent
    ? branches.size > 0
      ? "diverged"
      : "current"
    : location.version && branches.has(location.version)
      ? "diverged"
      : location.version
        ? "behind"
        : report?.location
          ? "unknown"
          : "none";
  const problem = report?.problem;
  const foreign = report?.foreignSync;
  const need: Need = problem
    ? report?.absent
      ? absentNeed(problem)
      : needOf(problem)
    : report?.proposed
      ? { kind: "proposed" }
      : foreign && !foreign.excluded
        ? { kind: "foreignSync", tool: foreign.tool, folder: foreign.folder }
        : { kind: "nothing" };
  return { standing, need, backupOnly: report?.effectiveMode === "backup" };
}
