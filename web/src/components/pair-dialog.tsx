import { useMutation, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { ErrorNote } from "@/components/ui/error-note";
import { Dot } from "@/components/ui/misc";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { api } from "@/lib/api";
import { live } from "@/lib/live";
import { copyLabel, useCopy } from "@/lib/use-copy";
import { m } from "@/paraglide/messages";

/** One system's install command, what it does, and how to update an agent that is there. */
function InstallCommand({
  text,
  command,
  updateCommand,
  steps,
}: {
  text: string;
  command?: string;
  updateCommand?: string;
  steps: string[];
}) {
  const { state: copyState, copy } = useCopy();
  return (
    <>
      <DialogDescription>{text}</DialogDescription>
      <div className="flex flex-wrap items-center gap-2">
        <code
          // The command scrolls sideways on a narrow screen; the keyboard reaches it only with a tab stop
          // biome-ignore lint/a11y/noNoninteractiveTabindex: a scrollable region must be focusable
          tabIndex={0}
          className="min-w-0 flex-[1_1_420px] overflow-x-auto rounded-md border bg-background px-3 py-2.5 font-mono text-[13px] whitespace-nowrap focus-visible:outline-none focus-visible:ring-[3px] focus-visible:ring-ring"
        >
          {command ?? "…"}
        </code>
        <Button variant="outline" onClick={() => command && copy(command)} disabled={!command}>
          {copyLabel(copyState)}
        </Button>
      </div>
      <ol className="flex list-decimal flex-col gap-1 pl-5 text-[13px] text-muted-foreground">
        {steps.map((step) => (
          <li key={step}>{step}</li>
        ))}
      </ol>
      <p className="text-[13px] text-muted-foreground">
        {m.pair_update()} <code className="break-all font-mono text-foreground">{updateCommand ?? "…"}</code>
      </p>
    </>
  );
}

/** Shows the one-line install command and waits until the new device shows up. */
export function PairDialog({ children }: { children: React.ReactNode }) {
  const [open, setOpen] = useState(false);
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

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>{children}</DialogTrigger>
      <DialogContent className="max-w-2xl">
        <DialogTitle>{m.pair_title()}</DialogTitle>
        <Tabs defaultValue="linux" className="flex flex-col gap-4">
          <TabsList aria-label={m.pair_system()}>
            <TabsTrigger value="linux">{m.system_linux()}</TabsTrigger>
            <TabsTrigger value="windows">{m.system_windows()}</TabsTrigger>
          </TabsList>
          <TabsContent value="linux" className="gap-4">
            <InstallCommand
              text={m.pair_text()}
              command={code.data?.command}
              updateCommand={code.data?.updateCommand}
              steps={[m.pair_step1(), m.pair_step2(), m.pair_step3()]}
            />
          </TabsContent>
          <TabsContent value="windows" className="gap-4">
            <InstallCommand
              text={m.pair_text_windows()}
              command={code.data?.windowsCommand}
              updateCommand={code.data?.windowsUpdateCommand}
              steps={[m.pair_step1_windows(), m.pair_step2(), m.pair_step3()]}
            />
            <p className="text-[13px] text-muted-foreground">{m.pair_windows_new()}</p>
          </TabsContent>
        </Tabs>
        <ErrorNote error={code.error} />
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
