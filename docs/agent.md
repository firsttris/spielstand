---
description: >-
  The Spielstand agent on each PC: what it does on its own, its commands, the Steam launch option, the tray icon and its files.
---

# The agent

`spielstand-agent` runs on every PC as a systemd user service (on [Windows](windows.md) too, without
systemd). It backs up your saves, loads new ones from the server and asks when two PCs disagree.

## What it does on its own

| When | The agent |
|---|---|
| a save has not changed for 10 seconds | makes a version, in both [modes](how-it-works.md#modes-sync-or-back-up-only), also while the game runs |
| a game ends (seen within 5 seconds, native and Proton) | syncs it |
| another PC uploads | loads the new state, if the game is not running and the saves here are unchanged since the last sync |
| every 30 minutes, and after it reconnects | catches up on what it missed, e.g. while asleep |
| every 6 hours, and when game folders, custom games or prefix choices change in the web UI | scans for new games |

A save in a new folder is seen within 10 minutes.

### A game started without the launch option

Once the game runs (seen within 5 seconds), nothing is loaded into it, and the game itself is never
touched. A notification says so if

- another PC is playing it,
- the server has a newer state that is not on this PC, or
- a conflict is open.

Quitting without saving loses nothing: the newer state is loaded once the game is closed.
[The launch option](#the-steam-launch-option) loads it before the start.

### Offline

The agent keeps working. Versions wait in the outbox and go up when the server is back, in order per
game; one that does not get through holds up only its own game.

- A transfer ends once nothing moves for a minute (two for an upload); before a game starts it may
  take 10 minutes in all.
- If the server cannot say whether it knows the state on the disk, that state is kept and nothing is loaded.
- A version the server refuses as invalid, or whose package is gone from the disk, leaves the outbox.
  A refused one is kept in `outbox/rejected/` with its manifest. The game's files are packed again
  right away or at the next backup, and later versions still go up.

### When a backup fails

A backup retries up to three times if save files change while it runs. If all attempts fail:

- a background backup waits for another quiet period and tries again,
- a manual or session backup reports an error,
- a load stops if its safety backup fails.

If synchronization before a start fails for any reason, the launch option starts the game with the
local saves.

An open conflict is announced once, not at every catch-up.

> [!WARNING]
> Backing up a running game cannot guarantee that its save files are consistent with each other.

### What it keeps on disk

Once a day, packages in the cache and files in the trash older than 30 days are removed. Kept:

- the version each game is at on this PC,
- versions that wait for upload, and all of `outbox/rejected/` (the server never had those),
- what an interrupted load still needs.

A server that was [rebuilt](recovery.md#rebuilding-a-lost-server) without a version you played on
this PC gets it again from the cache. After more than a month off, or when the clock jumped, the
agent waits a day before it removes anything.

### CPU and disk use

The service runs at low CPU and disk priority, and the install script limits it to one core. An
update from the web UI keeps that service file; running the install script again writes a new one.
The scan takes a tenth of a core and waits while a game runs.

## The tray icon

On Linux, the running service shows an icon with a gamepad in the panel's tray (system tray,
notification area). Its colour is the state; the tooltip says it in words, with the game and why.

| Icon | |
|---|---|
| green | connected to the server, nothing to do |
| grey | offline: the server is not reachable, new versions wait in the outbox |
| blue | uploading or loading a game's saves |
| orange | a conflict: this PC's state of a game is a branch the web UI asks about |
| red | a problem: a game cannot be loaded or backed up here (no or several Wine prefixes, a drive that is not mounted, a failed load or backup, …) |

A conflict or problem stays until resolved, and the panel is asked to draw attention to it.

The menu:

- opens the web UI,
- syncs every game now (running games are left alone, back-up-only games are not written to),
- lists the games synced lately and what waits for upload,
- shows the agent's version.

KDE Plasma shows the icon; GNOME needs the AppIndicator extension (on in Ubuntu). The Steam Deck
shows it in desktop mode; for gaming mode there is a [plugin](gaming-mode.md). Without a panel that
shows it, the agent works as before.

To leave it out, set `Environment=SPIELSTAND_TRAY=0` with `systemctl --user edit spielstand-agent`
and restart the service.

## Its language

The agent, its notifications, the tray menu and the install script speak German if the session does
(`LC_ALL`, `LC_MESSAGES` or `LANG` begins with `de`), else English. To choose, set
`SPIELSTAND_LANG=de` or `en`; for the service with `systemctl --user edit spielstand-agent`:

```ini
[Service]
Environment=SPIELSTAND_LANG=en
```

## Where it looks for saves

The agent uses [Ludusavi](ludusavi.md)'s scanner and its manifest of over 10,000 games. Besides
Steam, Heroic, Lutris, Faugus and the default Wine prefix, it looks in:

- **Game folders** you set per PC (*Devices*, the gear, *Manage*), e.g. `~/Games`: Wine prefixes up
  to three folders deep, and the games installed there.
- **[Laufzeit](https://github.com/firsttris/laufzeit)**: every prefix and game in its library, see
  [Games in Wine prefixes](how-it-works.md#games-in-wine-prefixes).
- **A prefix chosen in the web UI** for a game on this PC.
- **[Switch emulators](emulators.md)**: Eden, Citron, yuzu, Suyu, Sudachi and Ryujinx.
- **[Custom games](custom-games.md)**: games the manifest lacks, or more places for one it knows,
  added in the web UI or proposed from a PC.

The game's page shows where each PC keeps the save, which other tool syncs it and what is unclear.

<details>
<summary>Where Laufzeit's library is read</summary>

- `~/.config/com.tristan.laufzeit/config.json`, or the Flatpak's in
  `~/.var/app/io.github.firsttris.Laufzeit/config/`.
- Until Laufzeit's first start after its rename, Prefixr's folder `com.tristan.prefixr`.
- A game found there counts as installed, so a new PC loads its saves before the first start.
- A game you add or move to another prefix counts right away.

</details>

## Commands

| Command | |
|---|---|
| `spielstand-agent status` | pairing, server, what waits for upload, open conflicts |
| `spielstand-agent scan` | the games with saves on this PC |
| `spielstand-agent games` | every game this PC has something to do with: where its saves are, its mode, what is unclear |
| `spielstand-agent explain GAME` | one game: its save files, how they are stored, why it is synced or only backed up |
| `spielstand-agent custom list` / `add` / `remove` | [custom games](custom-games.md): list, try out (`--dry-run`) and propose, withdraw |
| `spielstand-agent choose GAME PATH` | the game's Wine prefix (or emulator save folder) on this PC, when several fit |
| `spielstand-agent backup-only GAME` | back a game up only, on every PC |
| `spielstand-agent conflict GAME mine\|theirs` | answer this PC's open [conflict](how-it-works.md#conflicts): keep its state, or load the current one (not while the game runs); `--seen VERSION` only if that is still the current state |
| `spielstand-agent skill install` | the skill for [Claude Code](custom-games.md#with-claude-code); the service keeps it up to date |
| `spielstand-agent sync [game]` | sync one game, or all, now; running games are left alone, and one that fails does not hold up the others |
| `spielstand-agent launch [--game NAME] %command%` | Steam launch option: load before, back up after |
| `spielstand-agent pair --server URL --code CODE [--name NAME]` | pair (the install script does this); pairing again keeps this PC the same device |
| `spielstand-agent run` | the background service itself, with the [tray icon](#the-tray-icon) |

`status`, `scan`, `games`, `explain` and `custom list` and `custom add` print JSON with `--json`, for
scripts and assistants. `games` and `explain` show an open conflict of this PC (`conflict`: this
PC's state and the server's current one, with the PC it came from). Its `theirs.id` is what `conflict
--seen` takes: if another PC has uploaded since you looked, nothing is done.

The service: `systemctl --user status spielstand-agent`, logs with
`journalctl --user -u spielstand-agent`.

## The Steam launch option

```
spielstand-agent launch %command%
```

Before the game starts, the agent saves what is on the disk and loads the newest state; after the
game ends, it backs up.

- If the service is busy with this game's saves, the start waits at most 20 seconds, then the game
  starts with the state on the PC and a notification says so.
- If the game already runs on this PC, nothing is loaded; a notification says so.
- If it runs on another PC right now, a desktop notification says so.

Steam games are recognised by their `SteamAppId`. For other launchers, pass the name as in the
Ludusavi manifest: `spielstand-agent launch --game "Hades II" %command%`.

## Files on the PC

| | |
|---|---|
| `~/.local/bin/spielstand-agent` | the program |
| `~/.config/spielstand/agent.toml` | server, device token, name, settings; readable only for you |
| `~/.local/share/spielstand/` | the local state, the outbox, the cache with what each package holds (`cached-versions/`) and the trash (30 days; files a load replaced or removed, in the same folders as on the disk), the locks between the agent's processes, the loads under way, the manifest cache, the settings from the server (`settings.json`) and the names of its games (`server-games.json`) |
| `~/.local/share/stellwerk-agent/ignore.d/spielstand.list` | the save folders Stellwerk leaves out, if Stellwerk is installed |
| `~/.config/systemd/user/spielstand-agent.service` | the service |

## Removing it

```bash
systemctl --user disable --now spielstand-agent
rm ~/.local/bin/spielstand-agent ~/.config/systemd/user/spielstand-agent.service
rm -r ~/.config/spielstand ~/.local/share/spielstand
```

Then remove the device in the web UI. Its versions stay on the server.
