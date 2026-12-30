<div align="center">

<h1>Your saves, on every PC.</h1>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/hero-dark.png">
  <img src="docs/screenshots/hero.png" alt="Spielstand: Stardew Valley was played on two PCs; both states side by side to continue with, the versions from every device and what loading one changes" width="900">
</picture>

**Self-hosted game save sync and backup for Linux PCs and the Steam Deck, a Ludusavi alternative with a web UI.**

Keeps the saves of every game the same on all your PCs, with every version kept and nothing ever overwritten.
One server on your home network, one small agent per PC, Google Drive as the offsite copy; free and open source.

[![CI](https://github.com/firsttris/spielstand/actions/workflows/ci.yml/badge.svg)](https://github.com/firsttris/spielstand/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/firsttris/spielstand?logo=github&label=release)](https://github.com/firsttris/spielstand/releases/latest)
[![License: AGPL-3.0](https://img.shields.io/badge/license-AGPL--3.0-blue)](LICENSE)
[![Docs](https://img.shields.io/badge/docs-firsttris.github.io%2Fspielstand-4f46e5?logo=astro&logoColor=white)](https://firsttris.github.io/spielstand/)
[![Docker pulls](https://img.shields.io/docker/pulls/tristanteu/spielstand?logo=docker&logoColor=white)](https://hub.docker.com/r/tristanteu/spielstand)

[Why?](#why-spielstand) •
[Features](#features) •
[Quick start](#quick-start) •
[FAQ](#faq) •
[Documentation](https://firsttris.github.io/spielstand/) •
[Development](#development)

🖼️ **[Tour in pictures](https://firsttris.github.io/spielstand/)**: the overview, a conflict, the version timeline and the devices, without installing anything

🧩 **Sibling projects**: to sync whole game folders between PCs, not only the saves, use [Stellwerk](https://speicherstadt.org/stellwerk/); to install and start Windows games on Linux, [Laufzeit](https://github.com/firsttris/laufzeit), whose prefixes Spielstand finds on its own

<sub>Deutsch: Spielstand synchronisiert Spielstände zwischen Linux-PCs und dem Steam Deck, selbst gehostet: jede Version bleibt erhalten, nichts wird überschrieben, Konflikte entscheidest du in der Weboberfläche. Die Oberfläche gibt es auf Deutsch und Englisch, die [Dokumentation](https://firsttris.github.io/spielstand/) auf Englisch.</sub>

</div>

> [!NOTE]
> **Early version (0.x):** Spielstand still changes from release to release. Turn on the
> [offsite mirror](https://firsttris.github.io/spielstand/recovery.html#what-the-mirror-holds) so every version
> also exists outside the server, and bring the agents to the server's version after every update
> (**Devices → Update**, see [Updating](https://firsttris.github.io/spielstand/installation.html#updating)).

## Why Spielstand?

**Play on any PC and pick up where you stopped.** 🎮 🐧

Ludusavi finds and backs up saves for almost every game, but syncing between PCs means each PC
backing up to and restoring from a shared cloud folder on its own, at the right moment, without ever
restoring an older state over a newer one. Steam Cloud covers only some games, and only Steam.
Spielstand puts a server with every version in the middle.

**For whom?** One person or household with several Linux PCs, a Steam Deck in desktop mode, games
from Steam, Heroic, Lutris, Faugus or Wine prefixes, and Switch emulators. The server runs on any Linux
server, NAS or Raspberry Pi with Docker or Podman; the agent on Bazzite, SteamOS, Fedora, Ubuntu,
Arch and every other distribution with systemd.

- **One source of truth**: a server on your network holds every version; PCs never write to a shared
  folder and never overwrite each other
- **No lost saves**: before anything lands on a disk, what was there becomes a version too; two PCs
  that disagree are a conflict you resolve, never a guess by timestamp
- **Nothing to remember**: the agent backs up after every session and brings the other PCs up to
  date; one command installs it
- **Your old backups come along**: Ludusavi backups, also on Google Drive, become versions with
  their date and comment

## Features

In short per area; the details are on the linked page of the [documentation](https://firsttris.github.io/spielstand/).

| Area | What Spielstand does |
|---|---|
| 🔄 [Sync](https://firsttris.github.io/spielstand/how-it-works.html) | Backs up every change to a save within seconds, loads what another PC uploaded as soon as the game is not running, gives a [new PC](https://firsttris.github.io/spielstand/how-it-works.html#a-new-pc) the newest state of every installed game; works offline, versions go up when the server is back |
| 🎚️ [Sync or back up only](https://firsttris.github.io/spielstand/how-it-works.html#modes-sync-or-back-up-only) | Per game: let Spielstand keep the PCs in step, or only keep versions of each PC's saves while another tool syncs them |
| 🚀 [Steam launch option](https://firsttris.github.io/spielstand/agent.html#the-steam-launch-option) | `spielstand-agent launch %command%` loads the newest state right before a game starts |
| 🛡️ [Safety](https://firsttris.github.io/spielstand/how-it-works.html#the-safety-rules) | Backup before every write, atomic writes with verification and rollback, [conflicts](https://firsttris.github.io/spielstand/how-it-works.html#conflicts) instead of overwrites, [older saves over newer ones](https://firsttris.github.io/spielstand/how-it-works.html#older-saves-over-newer-ones) caught and undone with one click |
| 🗂️ [Versions](https://firsttris.github.io/spielstand/how-it-works.html#versions) | Timeline per game as a graph (a conflict is a fork from the common ancestor) with PC, play time and reason; name, keep and download versions; load any version on any PC with a preview of the files that change; bring a removed version back within 30 days; [retention](https://firsttris.github.io/spielstand/how-it-works.html#retention): all for 7 days, daily for 90, then weekly |
| 🔍 [Finding saves](https://firsttris.github.io/spielstand/agent.html#where-it-looks-for-saves) | The Ludusavi manifest for thousands of games: Steam, Heroic, Lutris, Faugus, [Wine prefixes](https://firsttris.github.io/spielstand/how-it-works.html#games-in-wine-prefixes) (one per game, also Laufzeit and `~/Games`); each game's page says where every PC keeps the save and why one is not in step |
| 🕹️ [Switch emulators](https://firsttris.github.io/spielstand/emulators.html) | Eden, Citron, yuzu, Suyu, Sudachi and Ryujinx, one game per title across emulators and profiles: play on in Ryujinx on the Deck where Eden on the desktop stopped |
| 🎮 [Gaming mode](https://firsttris.github.io/spielstand/gaming-mode.html) | A plugin for [Decky Loader](https://decky.xyz) on the Steam Deck: what waits for its upload, sync now, and answering a conflict without leaving gaming mode (new, not yet tried on a real Deck) |
| 🧩 [Custom games](https://firsttris.github.io/spielstand/custom-games.html) | Add what the manifest lacks in the web UI or on the command line, or let [Claude Code](#custom-games-with-claude-code) find the saves and propose it |
| 🤝 [Other sync programs](https://firsttris.github.io/spielstand/how-it-works.html#other-sync-programs) | Notices saves Syncthing still syncs and backs them up only; tells [Stellwerk](https://speicherstadt.org/stellwerk/) which folders to leave out |
| ☁️ [Backup and recovery](https://firsttris.github.io/spielstand/recovery.html) | Mirror of every version to Google Drive, any rclone remote or a folder; a lost server is rebuilt from it with one command |
| 🔔 [Notifications](https://firsttris.github.io/spielstand/configuration.html#notifications) | A message to your phone through [ntfy](https://ntfy.sh), or to any webhook, when a conflict waits for you, an older save was put over a newer one, the offsite copy fails or a PC has been away for weeks |
| 📦 [Coming from Ludusavi](https://firsttris.github.io/spielstand/ludusavi.html) | Takes over simple and differential backups, folders and ZIPs, also from Google Drive, with their date and comment |

Also: an overview with one card for what needs you, [cover art](https://firsttris.github.io/spielstand/configuration.html#cover-art) for every
Steam game, fetched once by the server (off with one setting) and shown in the games list or as a grid of covers (sorted by name, PC, last played or status), and with your own
[SteamGridDB](https://firsttris.github.io/spielstand/configuration.html#covers-from-steamgriddb) key also for Switch,
GOG, Epic and custom games, chosen by hand where the name is not a sure match; a live view of which PC plays what
right now and which PCs are behind,
a [tray icon](https://firsttris.github.io/spielstand/agent.html#the-tray-icon) on each PC that
shows whether the agent is connected and keeps a conflict in sight until it is resolved,
[agent updates](https://firsttris.github.io/spielstand/installation.html#updating) from the web UI,
[every setting](https://firsttris.github.io/spielstand/configuration.html) of server and agent,
a [password reset](https://firsttris.github.io/spielstand/recovery.html#forgotten-password),
light and dark (or like the system) and German and English, switched in the sidebar, and an agent that
speaks the language of the PC's session;
tested hard: a property-based simulation plays thousands of random histories of PCs, outages and
restores and checks that no save state is ever lost.

### Custom games with Claude Code

A game whose saves Spielstand does not find on its own becomes a custom game: a name and the paths
of its saves, in the web UI or with `spielstand-agent custom add`. Or let
[Claude Code](https://claude.com/claude-code) find them: `spielstand-agent skill install` gives it a
skill, kept up to date with every agent update, and a command line with `--dry-run` and JSON
output. A proposal is only backed up on its PC until you take it over in the web UI
([Custom games and Claude Code](https://firsttris.github.io/spielstand/custom-games.html)).

## Screenshots

<table>
  <tr>
    <td colspan="2"><a href="docs/screenshots/overview.png?raw=true"><picture><source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/overview-dark.png"><img src="docs/screenshots/overview.png" alt="Overview of all games with the PC they were last played on and their sync status"></picture></a><br><sub><b>Overview</b>: every game, where it was played last and whether every PC is current</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/screenshots/conflict.png?raw=true"><img src="docs/screenshots/conflict.png" alt="A game played on two PCs: both states side by side to choose from"></a><br><sub><b>Conflict</b>: played on two PCs without a sync, both states side by side with the play time and the files each side changed, you choose</sub></td>
    <td width="50%"><a href="docs/screenshots/versions.png?raw=true"><img src="docs/screenshots/versions.png" alt="Version timeline of a game with the files that change when loading it on a PC"></a><br><sub><b>Versions</b>: the timeline of a game and the files that change when loading one</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/screenshots/devices.png?raw=true"><img src="docs/screenshots/devices.png" alt="Devices page: PCs and Steam Deck with online status, the game currently played and agent updates"></a><br><sub><b>Devices</b>: online status, the game being played, agent updates</sub></td>
    <td width="50%"><a href="docs/screenshots/locations.png?raw=true"><img src="docs/screenshots/locations.png" alt="Where each PC keeps a game's save, in its own Wine prefix, and whether it is current"></a><br><sub><b>Where the saves are</b>: each PC's path, in its own Wine prefix, and whether it is current</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/screenshots/overwritten.png?raw=true"><img src="docs/screenshots/overwritten.png" alt="An alert: on one PC an older save replaced a newer one, with a button to bring the newer one back"></a><br><sub><b>Overwritten</b>: an older save replaced a newer one, one click brings it back</sub></td>
    <td width="50%"><a href="docs/screenshots/pairing.png?raw=true"><img src="docs/screenshots/pairing.png" alt="Pairing a new PC with a one-line install command"></a><br><sub><b>Add a PC</b>: one command with a pairing code</sub></td>
  </tr>
</table>

## Spielstand and the alternatives

Spielstand is made for one person or household with several Linux PCs who wants saves to follow them.

| | What it is | Where Spielstand differs |
|---|---|---|
| [Ludusavi](https://github.com/mtkennerly/ludusavi) | Backup tool for game saves, with cloud upload through rclone | A server with versions decides what each PC gets; uses Ludusavi's manifest and library and [takes over its backups](https://firsttris.github.io/spielstand/ludusavi.html) |
| [Steam Cloud](https://partner.steamgames.com/doc/features/cloud) | Valve's save sync for games that support it | Every game, any launcher, versions you can go back to |
| [Syncthing](https://syncthing.net) | File sync between devices | Knows games and running processes, keeps history, resolves conflicts per game |
| [Game Backup Monitor](https://mikemaximus.github.io/gbm-web/) | Backup tool that watches games on Windows and Linux | Sync between PCs with one server and a web UI |

## Quick start

Spielstand has two parts: the **server**, one container (`tristanteu/spielstand`, amd64 and arm64) on
a machine that is always on, and the **agent**, a small program on every PC you play on.
You need a Linux server, NAS or Raspberry Pi with Docker or Podman, and PCs with systemd (or
[Windows](https://firsttris.github.io/spielstand/windows.html), which is new).

Pick the way that suits your server:

- **Docker Compose:** take [`deploy/docker-compose.yml`](deploy/docker-compose.yml), set
  `SPIELSTAND_PUBLIC_URL`, then `mkdir -p data && sudo chown 1000:1000 data` (once; the container does
  not run as root) and `docker compose up -d`. See [The server](https://firsttris.github.io/spielstand/installation.html#1-the-server).
- **Podman Quadlet:** [`deploy/spielstand.container`](deploy/spielstand.container) into
  `~/.config/containers/systemd/`, then `systemctl --user daemon-reload && systemctl --user start spielstand`.
- **Just try it:** `docker run -d -p 8467:8467 -v spielstand:/data tristanteu/spielstand`
- **From an agent:** Give Claude Code or another coding agent this repository and SSH access to your
  server and say: "Set up Spielstand on my server, following the [installation guide](https://firsttris.github.io/spielstand/installation.html)."

Then open **http://homeserver:8467**, choose a password, go to **Devices → Add device** and run the
command it shows on each PC, as your normal user:

```bash
curl -fsSL http://homeserver:8467/install.sh | sh -s -- K7Q-2MX
```

The offsite copy is in [Google Drive](https://firsttris.github.io/spielstand/installation.html#2-google-drive-as-the-offsite-copy),
updates in [Updating](https://firsttris.github.io/spielstand/installation.html#updating), every
setting in [Configuration](https://firsttris.github.io/spielstand/configuration.html).

> [!IMPORTANT]
> Set `SPIELSTAND_PUBLIC_URL` to the address your PCs reach the server under: it goes into the install
> command. Everything the server keeps is in its data volume (`/data`); back it up or turn on the
> mirror, see [Backup and recovery](https://firsttris.github.io/spielstand/recovery.html#backing-up-the-server-itself).

## FAQ

<details>
<summary><b>What does Spielstand cost?</b></summary>

Nothing: it is open source (AGPL). You need a machine that is always on, such as a home server, a NAS
or a Raspberry Pi.
</details>

<details>
<summary><b>Can I sync game saves between my PC and the Steam Deck?</b></summary>

Yes. Install the agent on both (in desktop mode on the Deck); whatever you played last is loaded on
the other one when you start the game there. [How syncing works](https://firsttris.github.io/spielstand/how-it-works.html)
</details>

<details>
<summary><b>How can I be sure no save gets lost?</b></summary>

Before the agent writes to a disk, it stores what is there as a version; versions are never changed,
only added. The server moves a game's current state only when the PC's base is still current, and
decisions use the history of versions, never clocks. A property-based simulation plays thousands of
random histories of PCs, outages and restores against these rules.
[The safety rules](https://firsttris.github.io/spielstand/how-it-works.html#the-safety-rules)
</details>

<details>
<summary><b>Is there a web UI for Ludusavi backups?</b></summary>

Spielstand takes over Ludusavi backups, also from Google Drive, and shows them with every other
version in its web UI. [Coming from Ludusavi](https://firsttris.github.io/spielstand/ludusavi.html)
</details>

<details>
<summary><b>What happens if I play offline on two PCs?</b></summary>

Both states are kept. The web UI shows them side by side, with how long was played on each since
they split and which files each changed, and you pick the one to continue with; the other stays a
version. If each PC changed other files (two people, two save slots), you can also keep both. [Conflicts](https://firsttris.github.io/spielstand/how-it-works.html#conflicts)
</details>

<details>
<summary><b>Does it work with Proton and non-Steam games?</b></summary>

Yes. Saves in Wine and Proton prefixes, Heroic, Lutris and Faugus are found through the Ludusavi manifest.
When every game has its own prefix, Spielstand finds them in your game folders or in Laufzeit and
loads each save into that game's prefix on every PC.
</details>

<details>
<summary><b>Does it sync Switch emulator saves (Eden, Ryujinx, yuzu forks)?</b></summary>

Yes, without setup. Each title is its own game, and a save moves between emulators and profiles:
from Eden on one PC to Ryujinx on another. [Switch emulators](https://firsttris.github.io/spielstand/emulators.html)
</details>

<details>
<summary><b>A game's saves are not found. What now?</b></summary>

Add it as a custom game: a name and the paths of its saves, in the web UI or with `spielstand-agent
custom add`. Or run `spielstand-agent skill install` and ask Claude Code on that PC to find what is
missing. [Custom games and Claude Code](https://firsttris.github.io/spielstand/custom-games.html)
</details>

<details>
<summary><b>Does it run on Windows?</b></summary>

Yes, as a new part that has not been used on many PCs yet: a save goes from Proton on the Steam Deck
to the same game on Windows and back. Switch emulators and the tray icon are for Linux only.
[Windows](https://firsttris.github.io/spielstand/windows.html). The server runs anywhere Docker runs.
</details>

## Documentation

Everything in detail, with search: **https://firsttris.github.io/spielstand/**. To start,
[Installation](https://firsttris.github.io/spielstand/installation.html) and
[The agent](https://firsttris.github.io/spielstand/agent.html); for the background,
[How syncing works](https://firsttris.github.io/spielstand/how-it-works.html) with the safety rules,
conflicts and retention; for emergencies, [Backup and recovery](https://firsttris.github.io/spielstand/recovery.html).

## Development

[![Rust](https://img.shields.io/badge/Rust-b7410e?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![axum](https://img.shields.io/badge/axum-SQLite-003b57?logo=sqlite&logoColor=white)](https://github.com/tokio-rs/axum)
[![TypeScript](https://img.shields.io/badge/TypeScript-3178c6?logo=typescript&logoColor=white)](https://www.typescriptlang.org)
[![Bun](https://img.shields.io/badge/Bun-000000?logo=bun&logoColor=white)](https://bun.com)
[![React](https://img.shields.io/badge/React-149eca?logo=react&logoColor=white)](https://react.dev)
[![TanStack](https://img.shields.io/badge/TanStack-Router%20%7C%20Query-ff4154?logo=reactquery&logoColor=white)](https://tanstack.com)
[![Tailwind CSS](https://img.shields.io/badge/Tailwind%20CSS-06b6d4?logo=tailwindcss&logoColor=white)](https://tailwindcss.com)

Requirements: Rust (stable) and [Bun](https://bun.com) 1.5 (the version in `packageManager` of `web/package.json`).

```bash
git clone https://github.com/firsttris/spielstand && cd spielstand
cd web && bun install && bun run build && cd ..
cargo run -p spielstand-server --example demo   # demo data on :8467, password spielstand-demo
```

Architecture, tests, checks and releases are in [Development](https://firsttris.github.io/spielstand/development.html).

| Part | What it holds |
|---|---|
| `crates/protocol` | Types shared by server, agent and web UI (TypeScript through ts-rs) |
| `crates/core` | Pure logic: the sync decision, packing, portable paths, retention |
| `crates/server` | axum + SQLite: API, web UI (embedded), mirror, Ludusavi import, retention |
| `crates/agent` | The PC side: Ludusavi scanner, disk writes, sync, daemon, launch wrapper, Switch emulators |
| `decky` | The plugin for the Steam Deck's gaming mode (Decky Loader) |
| `web` | The web UI: React 19, TanStack Router and Query, Tailwind 4, shadcn/ui-style components, Paraglide; colours and fonts from [`@firsttris/design`](https://github.com/firsttris/design), shared with Stellwerk |
| `install` | `install.sh`, served by the server with its own address filled in |
| `docker` | The image: server, agent binaries, rclone |
| `docs`, `website` | The documentation and its website (Astro Starlight) |

## Contributing

Issues and pull requests are welcome. For a bug in syncing, please add the game, `spielstand-agent
status` and the agent log (`journalctl --user -u spielstand-agent`) of the PCs involved. Please run
the [checks](https://firsttris.github.io/spielstand/development.html#checks) before opening a pull request.

---

<div align="center">

⭐ **Like Spielstand?** A [star on GitHub](https://github.com/firsttris/spielstand) helps others find it.

[Report a bug](https://github.com/firsttris/spielstand/issues/new) &nbsp;·&nbsp; [Request a feature](https://github.com/firsttris/spielstand/issues/new) &nbsp;·&nbsp; [Documentation](https://firsttris.github.io/spielstand/)

More open-source apps for your own server: **[Windfenster](https://github.com/firsttris/windfenster)** (wind forecast), **[Schwarm](https://github.com/firsttris/schwarm)** (qBittorrent web UI), **[Haben](https://github.com/Speicherstadt/haben)** (bookkeeping)

<sub>License: <a href="LICENSE">AGPL-3.0</a> · © Tristan Teufel and contributors<br>
Changed versions you pass on or run for others must offer their source code under the AGPL; a commercial license without these obligations is available via <a href="https://teufel-it.de">teufel-it.de</a>.<br>
Spielstand is not affiliated with Ludusavi, Valve, Steam, SteamGridDB or Google.</sub>

</div>
