---
title: Gaming mode on the Steam Deck
description: >-
  A Decky Loader plugin for Spielstand: see what waits, sync now and answer a save conflict without
  leaving the Steam Deck's gaming mode.
---

# Gaming mode on the Steam Deck

The agent works in gaming mode as it does in desktop mode: it backs up after a game, loads what
another PC uploaded, and the [Steam launch option](agent.md#the-steam-launch-option) loads right before
a start. What gaming mode lacks is a place to see it: it has no tray, and the agent's
questions do not appear there. The plugin for [Decky Loader](https://decky.xyz) is that place.

!!! warning "Not yet tried on a Steam Deck"

    The plugin is built after Decky's own template and tested with stand-ins for Steam and for the
    agent, but nobody has run it on a real Deck so far. If something does not work, please
    [open an issue](https://github.com/firsttris/spielstand/issues). Your saves are safe either way: the
    plugin only runs the agent's commands, and the agent backs up before it writes.

## What it shows

In the quick access menu (**…**), under Decky's plug:

- **Played on two devices**: every open [conflict](how-it-works.md#conflicts) of this Deck, with both
  states and when they were saved. *Keep this device's state* or *Load the state of …* asks once more
  and then does it. The other state always stays a version. Nothing is loaded while the
  game runs, and nothing happens if another PC has uploaded since the page was shown: it then shows the
  new state.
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
