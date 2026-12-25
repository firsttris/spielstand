import type { ErrorCode } from "@/bindings/ErrorCode";
import { m } from "@/paraglide/messages";
import { ApiError } from "./api";

const texts: Record<ErrorCode, (error: { message: string; detail: string }) => string> = {
  notFound: () => m.error_not_found(),
  versionNeverKnown: () => m.error_not_found(),
  unauthorized: () => m.error_unauthorized(),
  badRequest: ({ message }) => m.error_refused({ message }),
  conflict: ({ message }) => m.error_refused({ message }),
  tooManyAttempts: () => m.error_too_many_attempts(),
  tooLarge: () => m.error_too_large(),
  internal: () => m.error_internal(),
  passwordTooShort: () => m.error_password_too_short(),
  passwordWrong: () => m.error_password_wrong(),
  alreadySetUp: () => m.error_already_set_up(),
  stateChanged: () => m.state_changed(),
  deviceOffline: () => m.error_device_offline(),
  deviceNameTaken: () => m.error_device_name_taken(),
  devicePlaying: () => m.error_device_playing(),
  keepBothImpossible: () => m.error_keep_both(),
  gameFolderNotAbsolute: () => m.error_game_folder(),
  importFailed: ({ detail }) => m.error_import({ detail }),
  importSourceUnknown: ({ detail }) => m.error_import_source({ source: detail }),
  coversOff: () => m.steamgriddb_off(),
  coverKeyMissing: () => m.error_cover_key_missing(),
  coverKeyMalformed: () => m.error_cover_key_malformed(),
  coverKeyRefused: () => m.error_cover_key_refused(),
  coverKeyFromEnvironment: () => m.steamgriddb_env(),
  coverSourceUnreachable: () => m.error_cover_source(),
  notifyAddressInvalid: () => m.error_notify_address(),
  notifyFailed: ({ detail }) => m.error_notify_failed({ detail }),
  customNoName: () => m.error_custom_no_name(),
  customSwitchName: () => m.error_custom_switch_name(),
  customNoPaths: () => m.error_custom_no_paths(),
  customTooManyPaths: () => m.error_custom_too_many_paths(),
  customPathTooLong: () => m.error_custom_path_too_long(),
  customNoAnchor: ({ detail }) => m.error_custom_no_anchor({ path: detail }),
  customTooBroad: ({ detail }) => m.error_custom_too_broad({ path: detail }),
  customParent: ({ detail }) => m.error_custom_parent({ path: detail }),
  customProtected: ({ detail }) => m.error_custom_protected({ path: detail }),
  customInstallDir: ({ detail }) => m.error_custom_install_dir({ path: detail }),
};

/** An answer of the Spielstand server with this code, or with any. Without a code it came from
 * somewhere else: a proxy in front of a server that is restarting, or no answer at all. */
export function hasCode(error: unknown, code?: ErrorCode): boolean {
  return error instanceof ApiError && error.code !== undefined && (code === undefined || error.code === code);
}

/** The session ended, or was never there. By the code: a proxy's own 401 says nothing about it. */
export function isUnauthorized(error: unknown): boolean {
  return hasCode(error, "unauthorized");
}

/** What went wrong, in the person's language. */
export function errorText(error: unknown): string {
  if (!(error instanceof ApiError)) return m.error_unreachable();
  const { code, message, detail, status } = error;
  // `Object.hasOwn`: a server newer than this page may know more codes.
  if (code && Object.hasOwn(texts, code)) return texts[code]({ message, detail: detail ?? message });
  return code ? m.error_refused({ message }) : m.error_status({ status });
}
