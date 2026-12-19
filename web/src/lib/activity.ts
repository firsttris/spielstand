/** Events grouped by day; within a day an event shows its time only when it differs from the one
 * above, so a burst of events in the same minute carries one time, not eight. */

export type Dated = { at: string };

export type DayGroup<T extends Dated> = {
  /** `YYYY-MM-DD` in local time. */
  day: string;
  /** 0 today, 1 yesterday, … */
  daysAgo: number;
  items: { item: T; showTime: boolean }[];
};

const pad = (n: number) => String(n).padStart(2, "0");

export function localDay(d: Date): string {
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

const minute = (d: Date) => `${localDay(d)} ${pad(d.getHours())}:${pad(d.getMinutes())}`;

function daysBetween(day: string, today: string): number {
  const [a, b] = [day, today].map((s) => {
    const [y, m, d] = s.split("-").map(Number);
    return Date.UTC(y ?? 0, (m ?? 1) - 1, d ?? 1);
  });
  return Math.round(((b ?? 0) - (a ?? 0)) / 86_400_000);
}

/** Groups items (newest first) by local day. */
export function groupByDay<T extends Dated>(items: readonly T[], now: Date = new Date()): DayGroup<T>[] {
  const today = localDay(now);
  const groups: DayGroup<T>[] = [];
  let lastMinute = "";
  for (const item of items) {
    const at = new Date(item.at);
    const day = localDay(at);
    let group = groups.at(-1);
    if (group?.day !== day) {
      group = { day, daysAgo: daysBetween(day, today), items: [] };
      groups.push(group);
      lastMinute = "";
    }
    const m = minute(at);
    group.items.push({ item, showTime: m !== lastMinute });
    lastMinute = m;
  }
  return groups;
}
