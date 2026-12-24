import type { VersionRow } from "@/bindings/VersionRow";
import { duration } from "@/lib/format";
import { m } from "@/paraglide/messages";

/** What the texts need of a version, listed or in the trash. */
type Told = Pick<VersionRow, "meta" | "fileCount" | "label">;

export function triggerText(row: Pick<Told, "meta">): string {
  const t = row.meta.trigger;
  const s = row.meta.sessionSeconds;
  if (row.meta.mergedFrom) return m.trigger_kept_both();
  switch (t) {
    case "session":
      return s ? m.trigger_session_for({ duration: duration(s) }) : m.trigger_session();
    case "interim":
      return m.trigger_interim();
    case "beforeRestore":
      return m.trigger_before_restore();
    case "catchUp":
      return m.trigger_catch_up();
    case "manual":
      return m.trigger_manual();
    case "import":
      return m.trigger_import();
  }
}

/** What the timeline shows under the date: a given name, or why the version exists. */
export function versionText(row: Told): string {
  const files = m.files_count({ n: row.fileCount });
  return row.label ? `${row.label} · ${triggerText(row)}` : `${triggerText(row)} · ${files}`;
}

/** Why the version exists and its files, without the play time: the timeline shows that apart. */
export function versionReason(row: Told): string {
  const why = row.meta.trigger === "session" ? m.trigger_session() : triggerText(row);
  return `${why} · ${m.files_count({ n: row.fileCount })}`;
}
