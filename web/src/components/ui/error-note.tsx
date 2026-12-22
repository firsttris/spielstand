import { errorText } from "@/lib/errors";
import { cn } from "@/lib/utils";

/** Why something did not work; nothing without an error. */
export function ErrorNote({ error, className }: { error: unknown; className?: string }) {
  if (!error) return null;
  return (
    <p role="alert" className={cn("text-[13px] text-destructive", className)}>
      {errorText(error)}
    </p>
  );
}
