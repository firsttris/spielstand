import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { ErrorNote } from "@/components/ui/error-note";
import { Dot } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { live } from "@/lib/live";
import { copyLabel, useCopy } from "@/lib/use-copy";
import { m } from "@/paraglide/messages";

/** Shows the one-line install command and waits until the new device shows up. */
export function PairDialog({ children }: { children: React.ReactNode }) {
  const [open, setOpen] = useState(false);
  const { state: copyState, copy: copyText } = useCopy();
  const known = useRef<Set<string>>(new Set());
  const code = useMutation({ mutationFn: api.pairCode });
  const devices = useQuery({
    queryKey: ["devices"],
    queryFn: api.devices,
    ...live(open ? 2_000 : 10_000),
  });
  const fresh = (devices.data ?? []).find((d) => !known.current.has(d.id));
  const { mutate } = code;

  // Only when the dialog opens: snapshot the devices known before pairing.
  // biome-ignore lint/correctness/useExhaustiveDependencies: devices are read once on open
  useEffect(() => {
    if (open) {
      known.current = new Set((devices.data ?? []).map((d) => d.id));
      mutate();
    }
  }, [open, mutate]);

  const copy = () => code.data && copyText(code.data.command);

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>{children}</DialogTrigger>
      <DialogContent className="max-w-2xl">
        <DialogTitle>{m.pair_title()}</DialogTitle>
        <DialogDescription>{m.pair_text()}</DialogDescription>
        <div className="flex flex-wrap items-center gap-2">
          <code
            // The command scrolls sideways on a narrow screen; the keyboard reaches it only with a tab stop
            // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrollable region must be focusable
            tabIndex={0}
            className="min-w-0 flex-[1_1_420px] overflow-x-auto rounded-md border bg-background px-3 py-2.5 font-mono text-[13px] whitespace-nowrap focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring"
          >
            {code.data?.command ?? "…"}
          </code>
          <Button variant="outline" onClick={copy} disabled={!code.data}>
            {copyLabel(copyState)}
          </Button>
        </div>
        <ErrorNote error={code.error} />
        <ol className="flex list-decimal flex-col gap-1 pl-5 text-[13px] text-muted-foreground">
          <li>{m.pair_step1()}</li>
          <li>{m.pair_step2()}</li>
          <li>{m.pair_step3()}</li>
        </ol>
        <p className="text-[13px] text-muted-foreground">
          {m.pair_update()}{" "}
          <code className="font-mono text-foreground">{code.data?.updateCommand ?? "…"}</code>
        </p>
        <div role="status">
          {fresh ? (
            <p className="flex items-center gap-2 text-sm text-success">
              <Dot className="bg-success" /> {m.pair_done({ device: fresh.name })}
            </p>
          ) : (
            <p className="flex items-center gap-2 text-[13px] text-muted-foreground">
              <Dot className="motion-safe:animate-pulse bg-primary" /> {m.pair_waiting()}
            </p>
          )}
        </div>
      </DialogContent>
    </Dialog>
  );
}
