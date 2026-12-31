---
description: >-
  Sync Nintendo Switch saves of Eden, Citron, yuzu, Suyu, Sudachi and Ryujinx between PCs and the Steam Deck.
---

# Switch emulators

The saves of Nintendo Switch emulators are synced like any other game's, with nothing to set up: the
yuzu family (**Eden**, **Citron**, **yuzu**, **Suyu**, **Sudachi**) and **Ryujinx** (also its
continuation Ryubing).

## One game per title

Every Switch title is a game of its own, whichever emulator holds it: a state from Eden on the desktop
loads into Ryujinx on the Steam Deck and back. Versions, conflicts, modes and alerts work as usual.

- It is named as the emulator knows it (*The Legend of Zelda: Tears of the Kingdom*). Its key is the
  title id (`Switch 0100F2C0115B6000`).
- The yuzu family knows the names of games installed to the NAND only. For games in a games folder the
  server looks the name up in [titledb](https://github.com/blawar/titledb)
  (`SPIELSTAND_SWITCH_TITLES` in the [configuration](configuration.md)).
- The emulator's own files in a save folder (`.yuzu_save_size`, `.citron_save_size`,
  `ExtraData0`/`1`) are left alone.

## Where the saves are

| Emulator | Folder | Flatpak |
|---|---|---|
| Eden | `~/.local/share/eden` | `dev.eden_emu.eden` |
| yuzu | `~/.local/share/yuzu` | `org.yuzu_emu.yuzu` |
| Citron, Suyu, Sudachi | `~/.local/share/citron`, `…/suyu`, `…/sudachi` | – |
| Ryujinx, Ryubing | `~/.config/Ryujinx` | `org.ryujinx.Ryujinx` |

`$XDG_DATA_HOME` and `$XDG_CONFIG_HOME` are honoured, and so is a NAND folder moved in the emulator's
settings (`nand_directory`, Eden's `save_directory`).

## Profiles

A save is loaded into each PC's **current profile**: in the yuzu family the one selected in the
emulator's settings, in Ryujinx the last one used. Profile ids may differ between PCs.

### Several people on one PC

The game stays with the profile its save came from. After a switch to another profile, nothing of it
is backed up or loaded until you choose on the game's page:

- Choose the profile folder whose save should be synced. It is used from then on, whoever plays.
- If you choose the other person's save, it is a state of its own, and you decide which one counts
  as a [conflict](how-it-works.md#conflicts).

## Ryujinx: start the game once

Ryujinx only uses save folders it created itself. Until a game has been started there once, the game's
page says *Start the game once in Ryujinx* for that PC; after that the save is loaded. The yuzu family
gets a save even before the first start.

## Several emulators on one PC

If more than one has a save of a game, the game's page asks which one for that PC. Until you choose,
nothing of it is backed up or loaded there. A save folder Eden links to Ryujinx ("Link to Ryujinx")
counts once.

## While an emulator runs

Every Switch game on that PC counts as open, since the running title can't be seen: changes are backed
up, nothing is written. Newer states from other PCs are loaded right after you close the emulator.

## Not supported yet

- Portable installs (a `user` folder next to the emulator, Ryujinx's `portable` folder).
- Citron's custom and mirrored save paths.
- Saves that belong to the device rather than a profile (few games use them).
