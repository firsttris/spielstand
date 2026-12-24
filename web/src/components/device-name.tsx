import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import type { Device } from "@/bindings/Device";
import { Button } from "@/components/ui/button";
import { ErrorNote } from "@/components/ui/error-note";
import { Input, Label } from "@/components/ui/input";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";

/** Gives the device another name; at first it has the PC's. */
export function DeviceName({ device }: { device: Device }) {
  const client = useQueryClient();
  const [name, setName] = useState(device.name);
  const rename = useMutation({
    mutationFn: () => api.renameDevice(device.id, name),
    // Everywhere: games, versions and activity name their device.
    onSuccess: () => client.invalidateQueries(),
  });
  const id = `name-${device.id}`;
  return (
    <form
      className="flex flex-wrap items-end gap-2"
      onSubmit={(e) => {
        e.preventDefault();
        rename.mutate();
      }}
    >
      <div className="flex min-w-48 flex-1 flex-col gap-1.5">
        <Label htmlFor={id}>{m.device_name()}</Label>
        <Input id={id} value={name} maxLength={60} required onChange={(e) => setName(e.target.value)} />
      </div>
      <Button type="submit" variant="outline" disabled={rename.isPending || name.trim() === device.name}>
        {m.device_rename()}
      </Button>
      <ErrorNote error={rename.error} className="w-full" />
    </form>
  );
}
