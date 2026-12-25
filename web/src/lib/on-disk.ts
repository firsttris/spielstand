import type { Device } from "@/bindings/Device";
import type { GameDetail } from "@/bindings/GameDetail";
import type { VersionRow } from "@/bindings/VersionRow";

/** What a loaded version meets: the version on the PC, `null` where it has no save, `undefined` where
 * nobody knows (a save that was never synced, or a problem with it). Without a PC chosen, the current
 * state. */
export function onDisk(
  { locations, versions }: Pick<GameDetail, "locations" | "versions">,
  device: Pick<Device, "id"> | undefined,
): VersionRow | null | undefined {
  if (!device) return versions.find((v) => v.isHead) ?? null;
  const there = locations.find((l) => l.deviceId === device.id);
  if (there?.version) return versions.find((v) => v.meta.id === there.version);
  const report = there?.report;
  const unclear = !there || report?.location || (report?.problem && !report.absent);
  return unclear ? undefined : null;
}
