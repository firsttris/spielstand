import { useMutation, useQueryClient } from "@tanstack/react-query";
import { SettingsIcon, Trash2Icon } from "lucide-react";
import { useState } from "react";
import type { Device } from "@/bindings/Device";
import { DeviceName } from "@/components/device-name";
import { GameFolders } from "@/components/game-folders";
import { Button } from "@/components/ui/button";
import { ConfirmButton } from "@/components/ui/confirm-button";
import { Dialog, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { ErrorNote } from "@/components/ui/error-note";
import { Separator } from "@/components/ui/misc";
import { api } from "@/lib/api";
import { m } from "@/paraglide/messages";

/** What is changed about a device rarely: its name, its game folders, and removing it (with a question). */
export function DeviceManage({ device }: { device: Device }) {
  const [open, setOpen] = useState(false);
  const client = useQueryClient();
  const remove = useMutation({
    mutationFn: () => api.removeDevice(device.id),
    onSuccess: () => {
      setOpen(false);
      return client.invalidateQueries({ queryKey: ["devices"] });
    },
  });
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button
          variant="ghost"
          size="icon"
          className="-mt-2 -mr-2 text-muted-foreground pointer-coarse:size-11"
          aria-label={m.device_manage_title({ device: device.name })}
          title={m.device_manage()}
        >
          <SettingsIcon />
        </Button>
      </DialogTrigger>
      <DialogContent>
        <div className="flex flex-col gap-1 pr-6">
          <DialogTitle>{m.device_manage_title({ device: device.name })}</DialogTitle>
          <DialogDescription>{m.device_manage_text()}</DialogDescription>
        </div>
        <DeviceName device={device} />
        <Separator />
        <GameFolders device={device} />
        <Separator />
        <div className="flex flex-col gap-2">
          <p className="text-[13px] text-muted-foreground">{m.device_remove_text()}</p>
          <ConfirmButton
            variant="outline"
            className="self-start border-destructive/50 text-destructive hover:bg-destructive-muted hover:text-destructive"
            question={m.device_remove_confirm({ device: device.name })}
            confirm={m.device_remove_do()}
            disabled={remove.isPending}
            onConfirm={() => remove.mutate()}
          >
            <Trash2Icon /> {m.device_remove()}
          </ConfirmButton>
          <ErrorNote error={remove.error} />
        </div>
      </DialogContent>
    </Dialog>
  );
}
