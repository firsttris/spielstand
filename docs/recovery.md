---
description: >-
  The offsite copy of every Spielstand version, rebuilding a lost server, backing up the server itself and a forgotten password.
---

# Backup and recovery

With an offsite mirror, a lost server is rebuilt with one command.

## What the mirror holds

With `SPIELSTAND_MIRROR` set, every version is copied there as it arrives, as a plain `tar.zst` that
you can also unpack without Spielstand (`tar --zstd -xf …`).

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

- A server writes only to its own mirror or an empty one, so a new server leaves a lost one's mirror
  as it is. *Settings → Data* says why nothing is copied, and names versions that could not be copied.
- With a new, empty mirror, every version is copied again.

**Not in the mirror:**

- Cover art: it is fetched again ([Cover art](configuration.md#cover-art)), also for games where you
  had chosen a cover by hand. Choose it again if it is wrong.
- The SteamGridDB key (it would lie there in plain text): enter it again, or get a new one on
  SteamGridDB.
- Device tokens: pair the PCs again.

<details>
<summary>The files in <code>_state</code></summary>

`heads.json`, `server.json` and `settings.json` are written again every ten minutes and after every
change.

Before a server started from an old backup replaces current states or settings it does not know, they
are kept as `_state/heads-<time>-….json` and `_state/settings-<time>-….json` (the newest 20 stay).
`heads` lists each game with its current version's id, which is also that version's file name.

</details>

## Rebuilding a lost server

Set up the new server with an empty data folder, the same `SPIELSTAND_MIRROR` and the rclone
configuration, then:

```bash
docker compose stop spielstand   # if it is running already
docker compose run --rm spielstand restore-from-mirror
docker compose up -d
```

All versions, current states, labels, *keep* marks, open conflicts, modes and custom games come back.

Then pair the PCs again; their saves are not touched. A PC that pairs under the same host name or
address as before is the same device again, with its game folders, chosen prefixes and proposed games.
At another address it is a new device: choose its folders and prefixes again.

> [!IMPORTANT]
> Restore before any PC uploads to the new server, or the restore stops and you have to start again
> with an empty data folder. The PC still has its saves.

The mirror may lack a PC's last upload. **Let each PC connect once before you play on it:** it uploads
the save again, and the game's page asks which of the two continues. Nothing is loaded over it before
you choose; if you play first, only the state after that is uploaded.

> [!NOTE]
> A mirror written by servers up to 0.3.17 has no `_state/settings.json`: every game comes back on
> *Synchronize*. Set the games you only want backed up (or the default mode) before you pair the PCs.

### If something is missing

Everything else is restored, and the command ends with a list of what is missing and why:

| Message about | What to do |
|---|---|
| **A version is damaged or cannot be read** | Put the file back if you have it from elsewhere, or try again if the connection failed. A second run adds only what is missing. |
| **The record of a version is missing** (its `.json` is lost or was never written) | Unpack the saves from the `.tar.zst` next to it by hand. |
| **`_state/server.json` is damaged** | Labels, *keep* marks and conflicts are only as they were when each version was copied. To fix it, put an earlier copy back and restore into an empty data folder again. |
| **`_state/settings.json` is damaged** | Every game is on *Synchronize*. Put an earlier copy back and run the restore again, or set modes, custom games, folders and prefixes before you pair the PCs. |
| **A custom game is refused** (it names a place no custom game may have) | Add the game again. |
| **No current state for a game** | See below. |
| **Another current state than in the mirror** | The server already had data from an older backup of its data folder. Its state stays current and the mirror's is marked *keep*: to continue from that one, open the game in the web UI and load it. |

**No current state** means the game's version is damaged, or `_state/heads.json` does not name the game
(servers up to 0.3.16 emptied that file when they started without their data before the restore).

1. Google Drive keeps earlier copies for 30 days: right-click `heads.json`, *Manage versions*, put back
   the last one that is not empty and run the restore again.
2. Without such a copy, pair a PC, open the game in the web UI and load the version to continue from.

The command also lists current states and settings an old-backup server replaced. Nothing is missing:
to continue from an earlier state, load the version with that time on the game's page; compare the
modes in earlier settings before you pair the PCs.

## Backing up the server itself

Everything is in the data volume (`/data`): `spielstand.db` and the `blobs/` folder. Stop the
container and copy the folder for a complete backup.

### Putting an old backup back

> [!IMPORTANT]
> If you have a mirror, run `restore-from-mirror` **before** you start the server. Otherwise it goes on
> from its older states.

The restore adds the versions made since the backup and names the games whose current state differs in
the mirror. For versions both have:

- One marked *keep* on either side is kept (and leaves the trash); a missing label is filled in.
- If a game's mode differs, *Back up only* wins.

If the restore refuses because the backup holds versions the mirror no longer has (retention removed
them), restore into an empty data folder instead.

Without a mirror, an older `spielstand.db` next to newer `blobs/` leaves packages it does not know:
the server removes them after 30 days.

## Forgotten password

Set a new one on the server:

```bash
docker compose exec spielstand spielstand-server reset-password 'a new password'
```

To change a password you know, use **Settings → General → Password of the web UI**. It ends every
other session, and unused pairing codes stop working.

## A PC broke

Its versions are on the server. Pair the new PC; its first sync loads the current state of every game
it has installed.
