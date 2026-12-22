import { useEffect, useState } from "react";
import type { Device } from "@/bindings/Device";
import type { VersionRow } from "@/bindings/VersionRow";

/** `first`, or what was chosen since. The page asks for new data every few seconds; what it showed
 * first stays the choice, so that a button never acts on something that took its place. */
function useKept(first: string | undefined, gone: (id: string) => boolean) {
  const [chosen, choose] = useState<string>();
  const kept = chosen !== undefined && !gone(chosen) ? chosen : first;
  useEffect(() => {
    if (kept !== undefined) choose(kept);
  }, [kept]);
  return [kept, choose] as const;
}

/** The version shown next to the list: the newest that is not the current state, until another one
 * is chosen. Replaced only when it no longer exists. */
export function useShownVersion(versions: readonly VersionRow[]) {
  const find = (id: string | undefined) => versions.find((v) => v.meta.id === id);
  const first = versions.find((v) => !v.isHead) ?? versions[0];
  const [id, choose] = useKept(first?.meta.id, (id) => !find(id));
  return [find(id), choose] as const;
}

/** The PC a version is loaded on: the first one connected, until another one is chosen. Never
 * replaced by another PC, also when it goes offline; `undefined` once it was removed. While `devices` are not `current` (from
 * an earlier visit), none is taken: the first one may have gone offline since. */
export function useTargetDevice(devices: readonly Device[], current: boolean) {
  const first = current ? devices.find((d) => d.online) : undefined;
  const [id, choose] = useKept(first?.id, () => false);
  return [devices.find((d) => d.id === id), choose] as const;
}
