import type { MirrorStatus } from "@/bindings/MirrorStatus";
import type { Overview } from "@/bindings/Overview";
import { m } from "@/paraglide/messages";

/** How the offsite copy stands. An error comes first: while it lasts, "nothing waits" means little. */
export function mirrorLine(mirror: MirrorStatus): string {
  if (!mirror.enabled) return m.status_mirror_off();
  if (mirror.lastError) return m.status_mirror_error();
  return mirror.pending > 0 ? m.status_mirror_pending({ n: mirror.pending }) : m.status_mirror_current();
}

/** "2 von 3 Geräten online · 13 Versionen · Spiegel aktuell": the overview's state in one line. */
export function statusLine(o: Overview): string {
  return [
    m.status_devices({ online: o.devicesOnline, total: o.devices }),
    m.status_versions({ n: o.versions }),
    mirrorLine(o.mirror),
  ].join(" · ");
}
