import { RefreshCwIcon, XIcon } from "lucide-react";
import { Button } from "@/components/ui/button";
import { m } from "@/paraglide/messages";

/** A choice or load the server refused because the game moved on after the page showed it. */
export function StateChanged({ onClose }: { onClose: () => void }) {
  return (
    <div
      role="alert"
      className="flex items-start gap-3 rounded-lg border border-sky-500/35 bg-info-muted px-4 py-3"
    >
      <RefreshCwIcon className="mt-0.5 size-4 shrink-0 text-info" />
      <p className="flex-1 text-sm">{m.state_changed()}</p>
      <Button size="icon" variant="ghost" className="size-6" aria-label={m.close()} onClick={onClose}>
        <XIcon />
      </Button>
    </div>
  );
}
