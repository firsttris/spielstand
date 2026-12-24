/** `/home/tristan/Games/Hades II/prefix/drive_c/users/steamuser/AppData/Roaming/Hades` →
 * `/home/tristan/…/Roaming/Hades`: the start says where, the end what; the middle goes. */
export function middleEllipsis(path: string, max = 48): string {
  if (path.length <= max) return path;
  const keep = max - 1;
  const tail = Math.ceil(keep * 0.6);
  const head = keep - tail;
  let start = path.slice(0, head);
  let end = path.slice(path.length - tail);
  // Cut at separators where that loses little, so whole folder names stay.
  const headSlash = start.lastIndexOf("/");
  if (headSlash > head / 2) start = start.slice(0, headSlash + 1);
  const tailSlash = end.indexOf("/");
  if (tailSlash !== -1 && tailSlash < tail / 2) end = end.slice(tailSlash);
  return `${start}…${end}`;
}

/** The folders and the last name with its separator: `~/Games/Hades` → `~/Games` and `/Hades`. */
export function splitLast(path: string): [folders: string, name: string] {
  const slash = path.replace(/\/+$/, "").lastIndexOf("/");
  return slash <= 0 ? ["", path] : [path.slice(0, slash), path.slice(slash)];
}
