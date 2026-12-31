---
description: >-
  Move from Ludusavi to Spielstand: existing backups, also on Google Drive, become versions with their date and comment.
---

# Coming from Ludusavi

Your old backups become versions in Spielstand, and every game
[Ludusavi](https://github.com/mtkennerly/ludusavi) knows, Spielstand knows (it uses Ludusavi's
library). On top you get sync between PCs, conflict handling and one web UI.

## Taking over existing backups

In the web UI: **Settings → Data → Take over from Ludusavi**. The source is either

- a folder on the server (mount it into the container), or
- an rclone remote, e.g. `gdrive:ludusavi-backup` when the backups are on Google Drive. The remote
  has to be [set up in rclone](installation.md) on the server; one described in the source itself
  (`:sftp,host=…:folder`) is refused.

Or on the command line:

```bash
docker compose exec spielstand spielstand-server import-ludusavi gdrive:ludusavi-backup
```

What you get:

- Every backup is a version with its original date, comment and lock (locked backups are marked *keep*).
- Simple and differential backups work, as folders and as ZIP files.
- The source is only read, and running the import twice adds nothing twice.

> [!NOTE]
> **Imported versions are never loaded on their own.** They show up in the timeline marked
> *taken over from Ludusavi*; the current state of a game comes from your PCs. To continue from an old
> backup, select it and *Load this version*.

## Paths

Imported backups load on a PC with another user name or library location: paths like
`/home/tristan/.local/share/…` (`/var/home/tristan/…` on Fedora Atomic and Bazzite) are stored
relative to the home folder or the Steam library (`<home>/…`, `<root:steam>/…`).

Saves inside a Wine prefix become `<prefix>/drive_c/users/<user>/…`, so they load into the game's
prefix on any PC ([Games in Wine prefixes](how-it-works.md#games-in-wine-prefixes)). If a backup holds
saves from several prefixes, the one with most of them is the game's.

### Two saves for one place

Two profiles of a prefix, or two people's home folders, can hold what is the same save on another PC.
If they differ:

- with a profile `steamuser`, its save is taken over and the import names the other;
- without one, the backup is not taken over and the import names both files.

## Games the manifest renames or drops

- **Renamed:** the game goes on under the name it already has versions under, on every PC; a game
  without versions gets the new name. If an older agent already started a second game under the new
  name, every PC goes on with that one and the old one stays. A mode or prefix chosen under the old
  name counts until you choose one under the new name.
- **No places left:** if the manifest no longer lists where a game a PC keeps in step saves, the game's
  page says so. Add the places as a [custom game](custom-games.md) of the same name, and it goes on.

## Ludusavi alongside

Nothing stops you from keeping Ludusavi for other things; Spielstand neither reads nor writes its
configuration. It is best not to restore the same games with both.
