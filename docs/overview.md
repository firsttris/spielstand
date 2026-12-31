---
description: >-
  All pages of the Spielstand documentation: installation, how syncing works, the agent, configuration, recovery and development.
---

# Spielstand

Keeps the saves of every game the same on all your Linux PCs and the Steam Deck: a server on your home
network holds every version, Google Drive (or any [rclone](https://rclone.org) remote) the offsite copy.

![Overview of all games with their sync status on every PC](screenshots/overview.png)

## Where to go next

| | |
|---|---|
| [Installation](installation.md) | the server with Docker or Podman, then one command per PC |
| [How syncing works](how-it-works.md) | versions, the rules that keep saves safe, conflicts, retention |
| [Coming from Ludusavi](ludusavi.md) | taking over existing backups |
| [The agent](agent.md) | commands, the Steam launch option, files on the PC |
| [Gaming mode on the Steam Deck](gaming-mode.md) | the Decky plugin: sync and answer conflicts without leaving gaming mode |
| [Windows](windows.md) | the agent on a Windows PC |
| [Custom games and Claude Code](custom-games.md) | games Spielstand does not find on its own, added by hand or by an assistant |
| [Switch emulators](emulators.md) | Eden, Citron, yuzu, Suyu, Sudachi and Ryujinx |
| [Configuration](configuration.md) | every setting of the server and the agent |
| [Backup and recovery](recovery.md) | the Google Drive mirror, rebuilding a server, a forgotten password |
| [Development](development.md) | building, checks, architecture, releases |
