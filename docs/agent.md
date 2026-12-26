# The agent

`spielstand-agent` runs on every PC as a systemd user service. It finds the saves, uploads new
versions, loads new ones from the server and asks when two PCs disagree.

## What it does on its own

- **When a save changes** it backs up: the agent watches every save folder, and once the files have
  been quiet for 10 seconds the new state becomes a version. That holds in both
  [modes](how-it-works.md#modes-sync-or-back-up-only) and also while the game runs. It watches
  the folder of each save file, not the folders below it, so a game whose saves lie far apart
  does not have it watch the whole disk; a save in a folder that is new is seen within 10 minutes.
  It looks at every game once when it starts, and after that only at the games whose files
  changed (or all of them if the system dropped change events).
- **When a game starts** without the launch option (seen within 5 seconds) nothing can be loaded
  any more; it says so if another PC is playing it, if the server has a newer state that is not
  loaded here, or if a conflict is open. Quitting without saving loses nothing: the newer state
  is loaded once the game is closed. The game itself is never touched.
- **After a game ends** (seen within 5 seconds, native and Proton) it syncs the game.
- **When another PC uploads**, the server tells it over a live connection; if the game is not
  running and the saves on this PC are unchanged since the last sync, it loads the new state. A
  connection on which nothing was heard for 75 seconds (after sleep, a change of Wi-Fi) is
  replaced, and every new one starts a catch-up.
- **Every 30 minutes** it catches up on anything missed (a PC that was asleep), **every 6 hours** it
  scans for newly installed games.
- **Offline** it keeps working: versions wait in the outbox and go up when the server is back. A
  game's versions go up in order; one that does not get through holds up only its own game. A
  transfer may take as long as it needs and ends once nothing moves for a minute (two for an
  upload); before a game starts it may take 10 minutes in all. If the server answers but cannot
  say whether it knows the state on the disk, that state is kept like offline and nothing is loaded.
  A version the server refuses as invalid (an older agent packed a save that changed meanwhile)
  leaves the outbox for `outbox/rejected/`, with its manifest next to it, and the game's files
  are packed again right away, or at its next backup; the versions after it still go up. The same
  happens when a waiting version's package is gone from the disk.
- **Once a day** it removes what is older than 30 days from its cache of packages and its
  trash. The package of the version a game is at on this PC stays, and so does every one that waits
  for its upload, everything a load that was cut off still needs, and all of `outbox/rejected/`: the
  server never had those. Until then the cache also answers for a server that was
  [rebuilt](recovery.md#rebuilding-a-lost-server) without a version you played on here: the PC sends that
  one again. After more than a month off, or when the clock jumped, it waits a day
  before it removes anything.

It stays in the background: the service runs at low CPU and disk priority, and the service file the
install script writes holds it to one core. An update from the web UI keeps the service file; running
the install script again writes a new one. The scan for games takes a tenth of a core, however long that takes, and waits while a game
runs (then it goes on with the disk as it is, saves the game made meanwhile included). It lists every folder at most once and tries a game's paths only where the folders they name
exist (a Steam game only where its id is in `compatdata` and `userdata`, a Wine game only in the
prefixes that have its first folder), and never in fewer places than Ludusavi itself would. It runs
at most every 6 hours, also across restarts and updates, not at the 6 hours while a game it knows
runs, and when the game folders, custom games or prefix choices change in the web UI. Which games
the launchers have installed is read again when a launcher installs or removes one or Steam's non-Steam
games change (looked at every 10 minutes), so a newly installed game counts as running the first time it is started. Catching up rests between the
games and reads only the save files that changed since it last read them (and each once a day).
Reports and the save watcher go by the places the last look at a game's saves found. The agent
connects first, so the web UI shows it online with its version right away, also during that scan.

A backup checks whether save files changed, appeared or disappeared while it ran and retries
up to three times. If all attempts fail, background backups wait for another quiet period and
retry, even without another file event.
An open conflict is announced once, not at every catch-up.
Manual and session backups report an error if all attempts fail; loading a version stops if its
required safety backup fails. The launch command lets the game start with local saves if
synchronization fails.

Backing up a running game cannot guarantee consistency across its save files.

## Updates

When the server is newer, the web UI offers to update the agent of each PC, or all at once. The
agent then:

1. waits for no game: while one runs it changes nothing and says so,
2. loads the released agent of the server's version (the server sends it on to the GitHub release)
   and its signature,
3. checks the signature with the key it was built with. What the project did not sign, or an older
   version, is refused before it runs, whoever sent it: a server somebody took over, or anyone on
   the way to it, cannot hand out another program as an update,
4. starts it once to see that it runs here, puts it in its place and goes on as the new version.

The first install has no key to check with: it trusts the server's address, so use HTTPS or a network
you trust for it. An agent up to 0.3.22 takes its next update without a signature as well.

A PC without the internet needs the release's binary and its `.sig` file in the server's
[`SPIELSTAND_AGENT_DIR`](configuration.md), under the names they have in the release.

## The tray icon

While the service runs, the agent shows an icon in the panel's tray (system tray, notification
area), a rounded square with a gamepad in it, in the colour of its state:

| Icon | |
|---|---|
| green | connected to the server, nothing to do |
| grey | offline: the server is not reachable, new versions wait in the outbox |
| blue | uploading or loading a game's saves |
| orange | a conflict: this PC's state of a game is a branch the web UI asks about |
| red | a problem: a game cannot be loaded or backed up here (no or several Wine prefixes, a drive that is not mounted, a failed load or backup, …) |

The state shows only in the colour; the tooltip says it in words. A conflict or a problem stays at the icon until it is resolved, and the panel is asked to draw
attention to it; the tooltip says which game and why. The menu opens the web UI, starts a sync of
every game now (the same as the catch-up: games that are running are left alone, games that are
only backed up are not written to), lists the games synced lately and what waits for upload, and
shows the agent's version.

The icon uses the StatusNotifierItem protocol over D-Bus and is part of the program. KDE Plasma
shows it; GNOME needs the AppIndicator extension (Ubuntu has it switched on; elsewhere it is one
extension to install). The Steam Deck shows it in desktop mode; for gaming mode there is a [plugin](gaming-mode.md). Without a panel
that shows it the agent works as before, and the icon appears as soon as one starts, also after the
panel restarts. To leave it out, set `Environment=SPIELSTAND_TRAY=0` with
`systemctl --user edit spielstand-agent` and restart the service.

## Its language

The agent's answers, notifications and tray menu are in German when the PC's session is (`LC_ALL`,
`LC_MESSAGES` or `LANG` begins with `de`), and in English otherwise; so is the install script. To
choose it, set `SPIELSTAND_LANG=de` or `en`; for the service with
`systemctl --user edit spielstand-agent`:

```ini
[Service]
Environment=SPIELSTAND_LANG=en
```

## Where it looks for saves

The agent uses [Ludusavi](ludusavi.md)'s scanner and its manifest of over 10,000 games. Besides
Steam, Heroic, Lutris and the default Wine prefix, it looks in:

- **Game folders** set per PC on the *Devices* page under *Manage* (e.g. `~/Games`): Wine prefixes up to three
  folders deep, and the games installed there.
- **[Laufzeit](https://github.com/firsttris/laufzeit)**: every prefix and game in Laufzeit's library
  (`~/.config/com.tristan.laufzeit/config.json`, or the Flatpak's in
  `~/.var/app/io.github.firsttris.Laufzeit/config/`). Until Laufzeit's first start after its rename
  the library is still in Prefixr's folder `com.tristan.prefixr`, and the agent reads it there.
  A game found there counts as installed on this PC, so a new PC loads its saves before the first
  start. The library and the game folders are read again at every catch-up, when a game ends and
  before a load, so a game you add or move to another prefix counts right away. See [Games in Wine prefixes](how-it-works.md#games-in-wine-prefixes).
- **A prefix chosen in the web UI** for a game on this PC.
- **Switch emulators**: Eden, Citron, yuzu, Suyu, Sudachi and Ryujinx, see
  [Switch emulators](emulators.md).
- **Custom games**: games the manifest lacks, or more places for one it knows, added in the web UI
  or proposed from a PC, see [Custom games and Claude Code](custom-games.md).

The PC reports to the server where each game's save is, which tool syncs it besides Spielstand and
what is unclear; the game's page shows it.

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

Before the game starts, the agent loads the newest state (after saving the one on the disk). If the
service is working on the game's saves at that moment, the start waits for it, at most 20 seconds;
then the game starts with the state on the PC, and a notification says so. It never downloads
Ludusavi's manifest first, if there is one; the service renews it once a day. If the game runs on this PC
already, also when it was started without the launch option, nothing is loaded, and a notification
says so. If the
game is running on another PC right now, a desktop notification says so. After the game ends, it backs up. Steam
games are recognised by their `SteamAppId`; for other launchers pass the name as in the Ludusavi
manifest: `spielstand-agent launch --game "Hades II" %command%`.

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
