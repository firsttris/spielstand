---
description: >-
  Move from Ludusavi to Spielstand: existing backups, also on Google Drive, become versions with their date and comment.
---

# Coming from Ludusavi

Spielstand finds saves with the same manifest as [Ludusavi](https://github.com/mtkennerly/ludusavi)
(it uses Ludusavi's library), so every game Ludusavi knows, Spielstand knows. What it adds is the
sync between PCs, with versions, conflict handling and one web UI, instead of a backup folder that
each PC reads and writes on its own.

## Taking over existing backups

In the web UI: **Settings → Data → Take over from Ludusavi**. The source is either

- a folder on the server (mount it into the container), or
- an rclone remote, e.g. `gdrive:ludusavi-backup` when the backups are on Google Drive. The remote
  has to be [set up in rclone](installation.md) on the server; one described in the source itself
  (`:sftp,host=…:folder`) is refused.

Every backup becomes a version with its original date, comment and lock (locked backups are marked
*keep*). Both simple and differential backups work, as folders and as ZIP files. The source is only
read. Running the import twice adds nothing twice.

On the command line:

```bash
docker compose exec spielstand spielstand-server import-ludusavi gdrive:ludusavi-backup
```

!!! note "Imported versions are never loaded on their own"
    They show up in the timeline marked *taken over from Ludusavi*. The current state of a game
    comes from your PCs. To continue from an old backup, select it and *Load this version*.

## Paths

Ludusavi stores the original paths, like `/home/tristan/.local/share/…` (`/var/home/tristan/…` on
Fedora Atomic and Bazzite). Spielstand stores paths relative to the home folder or the Steam library
(`<home>/…`, `<root:steam>/…`), so a version made on one PC loads on another with a different user
name or library location. Imported backups are converted the same way. Saves inside a Wine prefix
become `<prefix>/drive_c/users/<user>/…`, so they load into the game's prefix on any PC (see
[Games in Wine prefixes](how-it-works.md#games-in-wine-prefixes)). If a backup holds saves from several
prefixes, the one with most of them is the game's.

On another PC, two saves of a backup can be the same one: from two profiles of a prefix, or from two
people's home folders. If they differ, the one in the profile `steamuser` is taken over and the import
names the other. Without such a profile nothing tells which one is meant: that backup is not taken
over, and the import names both files.

## Games the manifest renames or drops

The manifest sometimes renames a game and keeps the old name as an alias. In Spielstand such a game
goes on under the name it already has versions under, on every PC, so its timeline does not end; a game
nobody has versions of yet gets the new name. If an older agent already began a second game under the
new name, every PC goes on with that one, and the old one stays as it is. A mode or a prefix chosen
under the old name counts until one is chosen under the new one.

If the manifest no longer has any places for a game that a PC keeps in step, the game's page says so,
instead of backing up nothing without a word. Add the places as a
[custom game](custom-games.md) of the same name, and it goes on.

## Ludusavi alongside

Nothing stops you from keeping Ludusavi for other things; Spielstand neither reads nor writes its
configuration. It is best not to restore the same games with both.
