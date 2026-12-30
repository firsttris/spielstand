---
title: Gaming mode on the Steam Deck
description: >-
  A Decky Loader plugin for Spielstand: see what waits, sync now and answer a save conflict without
  leaving the Steam Deck's gaming mode.
---

# Gaming mode on the Steam Deck

With the plugin for [Decky Loader](https://decky.xyz) you see and answer conflicts without leaving
gaming mode. The agent already syncs there as in desktop mode, and so does the
[Steam launch option](agent.md#the-steam-launch-option), but it has no tray and its questions do not
appear.

> [!WARNING]
> **Not yet tried on a Steam Deck.** The plugin is tested only with stand-ins for Steam and the agent.
> If something does not work, please [open an issue](https://github.com/firsttris/spielstand/issues).
> Your saves are safe either way: the plugin only runs the agent's commands, and the agent backs up
> before it writes.

## What it shows

In the quick access menu (**…**), under Decky's plug:

- **Played on two devices**: every open [conflict](how-it-works.md#conflicts) of this Deck, with both
  states and when they were saved. *Keep this device's state* or *Load the state of …* asks once more,
  then does it.
    - The other state always stays a version.
    - Nothing is loaded while the game runs.
    - If another PC has uploaded since the page was shown, nothing happens and the new state is shown.
- **Status**: how many games this Deck keeps in sync, what waits for its upload, and whether the server
  is reachable.
- **Sync now**: every game that is not running, right away.

It speaks German when Steam does, and English otherwise.

## Install it

1. Install and pair the agent in desktop mode ([Installation](installation.md)). It has to be as new as
   the plugin; the plugin says so if it is not.
2. Install [Decky Loader](https://decky.xyz).
3. In gaming mode open Decky's settings, switch on **Developer mode**, and under **Developer** choose
   *Install plugin from URL* with:

    ```text
    https://github.com/firsttris/spielstand/releases/latest/download/spielstand-decky.zip
    ```

Install it the same way again to update it. The plugin is not in Decky's store.
