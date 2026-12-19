import { useEffect, useRef, useState } from "react";
import { m } from "@/paraglide/messages";

/** `failed`: no clipboard (plain HTTP in the LAN is not a secure context) or it was refused. */
export type CopyState = "idle" | "copied" | "failed";

/** Writes to the clipboard and says whether that worked, as a value. */
export async function writeClipboard(
  text: string,
  clipboard: Pick<Clipboard, "writeText"> | undefined = globalThis.navigator?.clipboard,
): Promise<Exclude<CopyState, "idle">> {
  if (!clipboard) return "failed";
  try {
    await clipboard.writeText(text);
    return "copied";
  } catch {
    return "failed";
  }
}

/** The button's text for a state. */
export function copyLabel(state: CopyState): string {
  return state === "copied" ? m.copied() : state === "failed" ? m.copy_failed() : m.copy();
}

/** Copies text; `state` says for a moment whether it worked. */
export function useCopy(): { state: CopyState; copy: (text: string) => Promise<void> } {
  const [state, setState] = useState<CopyState>("idle");
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const copy = async (text: string) => {
    setState(await writeClipboard(text));
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setState("idle"), 2500);
  };
  return { state, copy };
}
