---
description: >-
  The offsite copy of every Spielstand version, rebuilding a lost server, backing up the server itself and a forgotten password.
---

# Backup and recovery

## What the mirror holds

With `SPIELSTAND_MIRROR` set, the server copies every version to the mirror as soon as it arrives:

```
Spielstand/
  elden-ring/
    20261017T092958939Z-0a2f18349905.tar.zst   the save files
    20261017T092958939Z-0a2f18349905.json      PC, time, parent, files, hashes
  _state/heads.json                            the current state of every game
  _state/server.json                           labels, kept versions, open conflicts, the history of removed versions
  _state/settings.json                         modes, hidden and custom games, the PCs with their folders and prefixes
  _state/heads-20261017T093000000Z-….json      an earlier list of current states (rarely there)
  _state/settings-20261017T093000000Z-….json   earlier settings (rarely there)
```

The first three files in `_state` are written again every ten minutes and after every change. A server writes
only to its own mirror or an empty one: if the mirror holds the versions of another server, it copies
nothing, and *Settings → Data* says why. So an empty server that starts on the mirror of a
lost one leaves it as it is. A version that cannot be copied is named there too; the others are
copied all the same. With a new, empty mirror, every version is copied again.

A server started from an old backup of its data folder names the older current states it knows. If the
mirror names one that server does not know, the previous list is kept first as
`_state/heads-<time>-….json`; the newest 20 stay. Each is readable as text: the game and the id of the
version that was current, which is also the name of its file. Settings that server does not know are
kept the same way as `_state/settings-<time>-….json`.

Cover art is not in the mirror; it is fetched again ([Cover art](configuration.md#cover-art)). Covers
you chose by hand are fetched automatically on a rebuilt server, so choose them again if one is
wrong. The SteamGridDB key is not in the mirror either: it would lie there in plain text, and a new
one takes a minute on SteamGridDB; enter it again after a rebuild.

The packages are plain `tar.zst` files; any version can be unpacked by hand
(`tar --zstd -xf …`) without Spielstand.

## Rebuilding a lost server

Set up the new server with an empty data folder, the same `SPIELSTAND_MIRROR` and the rclone
configuration, then:

```bash
docker compose stop spielstand   # if it is running already
docker compose run --rm spielstand restore-from-mirror
docker compose up -d
```

All versions, current states, labels, *keep* marks and open conflicts come back, and so do the modes
and the custom games. The PCs have to be paired again (the device tokens are not in the mirror on
purpose); their saves are not touched by that. A PC that pairs under the same host name or address as
before is the same device again, with its game folders, chosen prefixes and proposed games. At another
address it is a new device; choose its folders and prefixes again.

Servers up to 0.3.17 did not write `_state/settings.json`. From their mirror every game comes back on
*Synchronize*: set the games you only want backed up (or the default mode) before you pair the PCs.

If a PC has uploaded to the new server before the restore, the restore stops: start again with
an empty data folder. The PC still has its saves.

The mirror may lack what a PC uploaded in the last moments before the server was lost. That state is
still on the PC: it is uploaded again once the PC is paired, and the game's page asks which of the two
continues. Nothing is loaded over it before you chose. Let the PC connect once before you play on
there: if a game is played before that, only the state after it is uploaded.

If something cannot be restored, everything else is, and the command ends with a list of what is
missing and why:

- **A version is damaged or cannot be read**: put the file back if you have it from elsewhere, or try
  again if the connection failed. A second run adds only what is missing.
- **The record of a version is missing**: its `.json` is lost, or the server was lost before it wrote
  it. The saves are in the `.tar.zst` next to it and can be unpacked by hand.
- **`_state/server.json` is damaged**: labels, *keep* marks and conflicts are only what they were when
  each version was copied. Put an earlier copy back and restore into an empty data folder again.
- **`_state/settings.json` is damaged**: every game is on *Synchronize*. Put an earlier copy back and
  run the restore again, or set the modes, custom games, folders and prefixes before you pair the PCs.
- **A custom game is refused**: the file names a place no custom game may have. Add the game again.
- **No current state for a game**: its version is damaged, or `_state/heads.json` does not name the
  game. Servers up to 0.3.16 emptied that file when they started without their data before the
  restore. Google Drive keeps earlier copies for 30 days: right-click `heads.json`, *Manage
  versions*, put back the last one that is not empty and run the restore again. Without one, pair a
  PC, open the game in the web UI and load the version to continue from.
- **Another current state than in the mirror**: the server had data already, from an older backup of
  its data folder. The state it had stays current; the mirror's is marked *keep*, and to continue from it,
  open the game in the web UI and load that version.

The command also lists the current states a server from an old backup replaced in the mirror (see
above). Nothing is missing then: to continue from the earlier state, open the game in the web UI and
load the version with that time. Earlier settings are listed too: compare the modes in them before you
pair the PCs.

## Backing up the server itself

Everything is in the data volume (`/data`): `spielstand.db` and the `blobs/` folder. Stopping the
container and copying the folder is a complete backup. If you put an older `spielstand.db` back next to
newer `blobs/`, the packages it does not know stay for 30 days, then the server removes them.

If you put an old backup back and have a mirror, run `restore-from-mirror` **before** you start the
server: it adds the versions made since the backup and names the games whose current state in the
mirror is another one. Versions both have get the mirror's marks added: one marked *keep* on either side
is kept (and leaves the trash), and a label is filled in where there is none. If a game's mode differs, *Back up only* wins. Started without it, the server goes on from its older states. If the
restore refuses because the backup holds versions the mirror no longer has (retention removed them),
restore into an empty data folder instead.

## Forgotten password

To change a password you know, use **Settings → General → Password of the web UI**: it ends every other
session, and pairing codes nobody used yet stop working. One you forgot is set again on the server:

```bash
docker compose exec spielstand spielstand-server reset-password 'a new password'
```

## A PC broke

Its versions are on the server. Pair the new PC; its first sync loads the current state of every
game it has installed.
