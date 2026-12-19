import type { Overview } from "@/bindings/Overview";
import { m } from "@/paraglide/messages";

/** "2 von 3 Geräten online · 13 Versionen · Spiegel aktuell": the overview's state in one line. */
export function statusLine(o: Overview): string {
  const mirror = !o.mirror.enabled
    ? m.status_mirror_off()
    : o.mirror.lastError
      ? m.status_mirror_error()
      : o.mirror.pending > 0
        ? m.status_mirror_pending({ n: o.mirror.pending })
        : m.status_mirror_current();
  return [
    m.status_devices({ online: o.devicesOnline, total: o.devices }),
    m.status_versions({ n: o.versions }),
    mirror,
  ].join(" · ");
}
