import type { Activity } from "@/bindings/Activity";
import type { CoverChoice } from "@/bindings/CoverChoice";
import type { CoverGameHit } from "@/bindings/CoverGameHit";
import type { CoverOption } from "@/bindings/CoverOption";
import type { CustomGame } from "@/bindings/CustomGame";
import type { CustomGameRow } from "@/bindings/CustomGameRow";
import type { Device } from "@/bindings/Device";
import type { DeviceSettings } from "@/bindings/DeviceSettings";
import type { ErrorBody } from "@/bindings/ErrorBody";
import type { ErrorCode } from "@/bindings/ErrorCode";
import type { FileEntry } from "@/bindings/FileEntry";
import type { GameDetail } from "@/bindings/GameDetail";
import type { GameSummary } from "@/bindings/GameSummary";
import type { ImportReport } from "@/bindings/ImportReport";
import type { NotifyStatus } from "@/bindings/NotifyStatus";
import type { NotifyTarget } from "@/bindings/NotifyTarget";
import type { Overview } from "@/bindings/Overview";
import type { PairCode } from "@/bindings/PairCode";
import type { PairCodeState } from "@/bindings/PairCodeState";
import type { SaveMode } from "@/bindings/SaveMode";
import type { SeenState } from "@/bindings/SeenState";
import type { ServerSettings } from "@/bindings/ServerSettings";
import type { SessionInfo } from "@/bindings/SessionInfo";
import type { SteamGridDbStatus } from "@/bindings/SteamGridDbStatus";
import type { TrashedVersion } from "@/bindings/TrashedVersion";
import type { VersionPatch } from "@/bindings/VersionPatch";

export class ApiError extends Error {
  constructor(
    readonly status: number,
    message: string,
    /** What the refusal is; missing when the answer did not come from the Spielstand server. */
    readonly code?: ErrorCode,
    readonly detail?: string | null,
  ) {
    super(message);
  }
}

function errorBody(text: string): Partial<ErrorBody> {
  try {
    return (JSON.parse(text) as Partial<ErrorBody> | null) ?? {};
  } catch {
    return {}; // a page of a proxy, or plain text
  }
}

/** Every call goes through here: session cookie, CSRF header on writes, errors as `ApiError`. */
async function call<T>(method: string, path: string, body?: unknown): Promise<T> {
  const res = await fetch(path, {
    method,
    credentials: "same-origin",
    headers: {
      ...(body === undefined ? {} : { "content-type": "application/json" }),
      ...(method === "GET" ? {} : { "x-spielstand-csrf": "1" }),
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (!res.ok) {
    const text = await res.text();
    const { error = text, code, detail } = errorBody(text);
    throw new ApiError(res.status, error, code, detail);
  }
  const type = res.headers.get("content-type") ?? "";
  return (type.includes("application/json") ? res.json() : undefined) as Promise<T>;
}

const enc = encodeURIComponent;

export const api = {
  session: () => call<SessionInfo>("GET", "/api/session"),
  setup: (password: string) => call<SessionInfo>("POST", "/api/setup", { password }),
  login: (password: string) => call<SessionInfo>("POST", "/api/login", { password }),
  logout: () => call<void>("POST", "/api/logout"),
  /** Ends every other session. */
  changePassword: (current: string, next: string) =>
    call<void>("PUT", "/api/password", { current, new: next }),
  overview: () => call<Overview>("GET", "/api/overview"),
  games: () => call<GameSummary[]>("GET", "/api/games"),
  game: (id: string) => call<GameDetail>("GET", `/api/games/${enc(id)}`),
  /** What retention removed and can still be brought back, by marking it to be kept. */
  trash: (id: string) => call<TrashedVersion[]>("GET", `/api/games/${enc(id)}/trash`),
  /** `seen`: the state the page showed; the server refuses if the head moved since. */
  restore: (game: string, device: string, version: string, seen: SeenState) =>
    call<void>("POST", `/api/games/${enc(game)}/restore`, { device, version, seen }),
  /** The PC records what changed; without a change no version appears. */
  backUp: (game: string, device: string) => call<void>("POST", `/api/games/${enc(game)}/backup`, { device }),
  resolve: (game: string, version: string, seen: SeenState) =>
    call<void>("POST", `/api/games/${enc(game)}/resolve`, { version, seen }),
  keepBoth: (game: string, seen: SeenState) =>
    call<void>("POST", `/api/games/${enc(game)}/keep-both`, { seen }),
  patchVersion: (id: string, patch: VersionPatch) => call<void>("PATCH", `/api/versions/${enc(id)}`, patch),
  /** Served by this server from its own cache; the browser never loads a picture elsewhere. `tag`
   * changes with the picture, so a new one is not hidden behind the cached one. */
  coverUrl: (game: string, tag: string) => `/api/games/${enc(game)}/cover?v=${enc(tag)}`,
  setCover: (game: string, choice: CoverChoice) => call<void>("PUT", `/api/games/${enc(game)}/cover`, choice),
  /** The picker: SteamGridDB searched through this server, thumbnails served by it. */
  coverSearch: (name: string) => call<CoverGameHit[]>("GET", `/api/covers/search?q=${enc(name)}`),
  coverOptions: (sgdbGame: number) => call<CoverOption[]>("GET", `/api/covers/games/${sgdbGame}/options`),
  coverThumbUrl: (grid: number) => `/api/covers/thumbs/${grid}`,
  steamGridDb: () => call<SteamGridDbStatus>("GET", "/api/settings/steamgriddb"),
  /** The key is sent once and never comes back; the answer says only that one is set. */
  setSteamGridDbKey: (key: string) => call<SteamGridDbStatus>("PUT", "/api/settings/steamgriddb", { key }),
  removeSteamGridDbKey: () => call<SteamGridDbStatus>("DELETE", "/api/settings/steamgriddb"),
  notify: () => call<NotifyStatus>("GET", "/api/settings/notify"),
  /** The server sends a first message there, and keeps the address only if it arrived. */
  setNotify: (target: NotifyTarget) => call<NotifyStatus>("PUT", "/api/settings/notify", target),
  removeNotify: () => call<NotifyStatus>("DELETE", "/api/settings/notify"),
  versionFiles: (id: string) => call<FileEntry[]>("GET", `/api/versions/${enc(id)}/files`),
  downloadUrl: (id: string) => `/api/versions/${enc(id)}/download`,
  devices: () => call<Device[]>("GET", "/api/devices"),
  removeDevice: (id: string) => call<void>("DELETE", `/api/devices/${enc(id)}`),
  renameDevice: (id: string, name: string) => call<void>("PUT", `/api/devices/${enc(id)}/name`, { name }),
  updateDevice: (id: string) => call<void>("POST", `/api/devices/${enc(id)}/update`),
  pairCode: () => call<PairCode>("POST", "/api/pair-codes"),
  /** Whether a device was paired with the code by now. */
  pairCodeState: (code: string) => call<PairCodeState>("GET", `/api/pair-codes/${enc(code)}`),
  activity: (limit = 50) => call<Activity[]>("GET", `/api/activity?limit=${limit}`),
  importLudusavi: (source: string) => call<ImportReport>("POST", "/api/import", { source }),
  settings: () => call<ServerSettings>("GET", "/api/settings"),
  setDefaultMode: (defaultMode: SaveMode) => call<ServerSettings>("PUT", "/api/settings", { defaultMode }),
  /** `null` lets the game follow the default mode again. */
  setGameMode: (game: string, mode: SaveMode | null) =>
    call<void>("PUT", `/api/games/${enc(game)}/mode`, { mode }),
  setHidden: (game: string, hidden: boolean) =>
    call<void>("PUT", `/api/games/${enc(game)}/hidden`, { hidden }),
  setPrefix: (game: string, device: string, prefix: string) =>
    call<void>("PUT", `/api/games/${enc(game)}/prefix`, { device, prefix }),
  setGameFolders: (device: string, gameFolders: string[]) =>
    call<DeviceSettings>("PUT", `/api/devices/${enc(device)}/settings`, { gameFolders }),
  dismissAlert: (id: number) => call<void>("POST", `/api/alerts/${id}/dismiss`),
  customGames: () => call<CustomGameRow[]>("GET", "/api/custom-games"),
  /** Adds or changes a custom game for every device (a device's proposal is taken over). */
  putCustomGame: (game: CustomGame) => call<CustomGame>("PUT", "/api/custom-games", game),
  /** `changedAt`: the proposal the page showed; the server refuses if it changed since. */
  takeOverCustomGame: ({ game, changedAt }: CustomGameRow) =>
    call<void>("POST", `/api/custom-games/${enc(game.name)}/take-over`, { changedAt }),
  removeCustomGame: (name: string) => call<void>("DELETE", `/api/custom-games/${enc(name)}`),
};
