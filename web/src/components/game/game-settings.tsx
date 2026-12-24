import { SettingsIcon } from "lucide-react";
import type { GameDetail } from "@/bindings/GameDetail";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogTitle, DialogTrigger } from "@/components/ui/dialog";
import { Separator } from "@/components/ui/misc";
import { m } from "@/paraglide/messages";
import { CoverChoice } from "./cover-choice";
import { HideGame } from "./hide-game";
import { ModeSelect } from "./mode-select";

/** What is set once per game and rarely again: out of the way of the versions. */
export function GameSettings({ game }: { game: GameDetail }) {
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button variant="outline">
          <SettingsIcon /> {m.game_settings()}
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogTitle>{m.game_settings()}</DialogTitle>
        <DialogDescription>{m.game_settings_text()}</DialogDescription>
        <ModeSelect game={game} />
        <Separator />
        <CoverChoice game={game} />
        <Separator />
        <HideGame game={game} />
      </DialogContent>
    </Dialog>
  );
}
