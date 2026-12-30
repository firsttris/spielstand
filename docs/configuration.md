---
description: >-
  Every setting of the Spielstand server and agent: environment variables, notifications, cover art and offsite copy.
---

# Configuration

## Server

Every setting is an environment variable (or the matching command-line flag, e.g. `--public-url`).

| Variable | Default | |
|---|---|---|
| `SPIELSTAND_DATA` | `/data` | database, versions, trash |
| `SPIELSTAND_MAX_UNPACKED` | `17179869184` (16 GiB) | maximum decompressed upload size in bytes, including tar headers and padding; a package may in any case not decompress to more than its manifest's files take |
| `SPIELSTAND_LISTEN` | `0.0.0.0:8467` | address and port |
| `SPIELSTAND_PUBLIC_URL` | from the request | the address PCs use; goes into the install command |
| `SPIELSTAND_MIRROR` | – | offsite copy: an rclone remote (`gdrive:Spielstand`) or a folder |
| `SPIELSTAND_RCLONE` | `rclone` | the rclone program |
| `SPIELSTAND_AGENT_DIR` | `/usr/share/spielstand/agent` | agent binaries served at `/download/agent/<arch>` (`x86_64-windows` for Windows) |
| `SPIELSTAND_SECURE_COOKIES` | `false` | set `true` behind HTTPS |
| `SPIELSTAND_SWITCH_TITLES` | titledb's `US.en.json` | names of Switch titles the emulator did not give: a URL or a file, loaded weekly; empty turns it off |
| `SPIELSTAND_COVERS` | `true` | fetch each game's [cover](#cover-art) once; `false` contacts neither Steam, GitHub nor SteamGridDB for covers |
| `SPIELSTAND_STEAMGRIDDB_KEY` | – | your [SteamGridDB](#covers-from-steamgriddb) API key, for covers Steam has none of; can be entered in the web UI instead |
| `SPIELSTAND_STEAM_IDS` | Ludusavi's `manifest.yaml` | which Steam app a game is: the Ludusavi manifest as a URL or a file, loaded weekly |
| `RCLONE_CONFIG` | `/data/rclone/rclone.conf` | in the image |
| `RUST_LOG` | `info` | log level |

### Cover art

The web UI shows each game's portrait cover, small in the games list or large in its grid view. The server takes the game's Steam id from the
[Ludusavi manifest](https://github.com/mtkennerly/ludusavi-manifest), asks Steam where the cover
is and downloads it once into `<data>/covers`; the browser loads it only from the server, never from
Steam. At most one picture a second and 100 games per round; a game Steam has no cover for is asked
again after 30 days. Games without one keep a coloured tile with their initials, unless
[SteamGridDB](#covers-from-steamgriddb) has one. The pictures belong to their publishers and
artists and are only shown to you. With `SPIELSTAND_COVERS=false` nothing is downloaded; covers
already fetched are still shown. A server without internet works as before, with tiles. Covers are
not part of the [mirror](recovery.md#what-the-mirror-holds): a rebuilt server fetches them again.

#### Covers from SteamGridDB

[SteamGridDB](https://www.steamgriddb.com/) has covers for what Steam lacks: Switch games, custom
games, games only on GOG, Epic or elsewhere. It needs an API key of your own:

1. Sign in on steamgriddb.com (free; with a Steam account).
2. **Preferences → API** (`https://www.steamgriddb.com/profile/preferences/api`): copy the key.
3. In Spielstand, **Settings → Games → Covers from SteamGridDB**: paste it and save. Or set
   `SPIELSTAND_STEAMGRIDDB_KEY`; then the web UI shows that it is set there and cannot change it.

The key stays on the server: the web UI shows only that one is saved, and lets you replace or
remove it. It is not logged and not in the [mirror](recovery.md#what-the-mirror-holds).

What is sent to SteamGridDB: your key, and the **names of your games** (or their Steam ids) for
the games Steam has no cover for. Nothing about your saves or devices. The pictures come from its
CDN to the server; the browser loads them, and the thumbnails in the picker, only from the server.

Steam is asked first; SteamGridDB only for a game Steam has no cover for, and with the same
manners: one request a second, at most 100 games per round, a game it has nothing for asked again
after 30 days, a refused key not used again until you enter another. Only still PNG, JPEG and WebP
pictures in portrait (600×900) up to 4 MB are kept.

A game with a Steam id is looked up by it. Any other game by its name (a Switch game by the name of
its title, never by the title id): only a game whose name is the same, ignoring case, spaces and
punctuation, and only if exactly one game on SteamGridDB has it. Otherwise the tile stays; a wrong
cover is worse than none.

To fix one by hand, open the game: **Game settings → Choose cover** searches SteamGridDB (also by another
name) and shows its covers; the one you click is kept and never replaced automatically.
**Remove cover** brings the tile back for good; **Automatic again** undoes either.

![Choosing a cover from SteamGridDB](screenshots/cover-picker.png)

Spielstand is not affiliated with SteamGridDB.

### Notifications

A PC can wait for your answer while no page is open. Under **Settings → General → Notifications**
the server gets an address to write to when

- a [conflict](how-it-works.md#conflicts) waits for you,
- another program [put an older save over a newer one](how-it-works.md#older-saves-over-newer-ones),
- the offsite copy has failed for an hour,
- a PC has not connected for three weeks.

Each is told once, and again only when it happens again; what is new within a minute comes in one
message. A message that does not arrive is sent again until it does. With `SPIELSTAND_PUBLIC_URL` set,
it links to the page that settles it.

**ntfy**: install the [ntfy](https://ntfy.sh) app, subscribe to a topic and enter its address, e.g.
`https://ntfy.sh/saves-x7k2m9`. Who knows a topic's name can read it, so pick one nobody guesses, or
use your own ntfy server. A topic with access control takes the access token as the password in the
address: `https://:tk_…@ntfy.example.org/saves`.

**Webhook**: any address that takes JSON by `POST`:

```json
{
  "title": "Spielstand needs you",
  "message": "Hades II was played on two PCs. Choose which state continues.",
  "url": "https://spielstand.home/games/Hades%20II",
  "notices": [{ "kind": "conflict", "game": "Hades II", "title": "Hades II" }]
}
```

`kind` is `conflict`, `overwritten`, `mirrorFailing` or `deviceAbsent`; `url` can be `null`, and the
first message, which tests the address, has no `notices`. An address that only redirects (`http://` to
`https://`, for example) is refused; enter the one it leads to.

The messages use the language the web UI had when you entered the address. They carry the names of
your games and PCs. The address stays on the server: it is not shown again and not in the
[offsite copy](recovery.md), so enter it again after a restore.

### Commands

```bash
spielstand-server serve                       # the default
spielstand-server import-ludusavi <source>    # folder or rclone remote
spielstand-server restore-from-mirror         # rebuild an empty server from SPIELSTAND_MIRROR
spielstand-server reset-password <password>   # and end all sessions and unused pairing codes
spielstand-server health                      # for the container health check
```

### Behind a reverse proxy

Spielstand needs WebSockets on `/api/agent/ws`. Set `SPIELSTAND_PUBLIC_URL` to the outside address
and `SPIELSTAND_SECURE_COOKIES=true` when it is served over HTTPS.

`SPIELSTAND_PUBLIC_URL` is also the address the install and update commands in the web UI show.
A PC paired under one address updates and pairs again under another one of the same host without
becoming a second device.

#### A proxy with its own certificate authority

A proxy for a name like `spielstand.home` usually signs with a CA of its own (Caddy's
`tls internal`), which no PC trusts yet. The agent uses the system's certificates, like curl and
the browser, so trust that CA once on every PC (as root; Fedora, Bazzite):

```sh
sudo cp root.crt /etc/pki/ca-trust/source/anchors/caddy-local.crt && sudo update-ca-trust
```

Caddy keeps it in its data folder under `pki/authorities/local/root.crt` (in the container
usually `/data/caddy/pki/authorities/local/root.crt`). On Debian and Ubuntu it goes to
`/usr/local/share/ca-certificates/caddy-local.crt`, followed by `sudo update-ca-certificates`; on
SteamOS and Arch `sudo trust anchor --store root.crt` does it.
Then set `SPIELSTAND_PUBLIC_URL=https://spielstand.home` and run the install command shown under
**Devices** once on each PC; it stays the same device.

## Agent

`~/.config/spielstand/agent.toml`, written when pairing:

```toml
server = "http://homeserver:8467"
device_id = "…"
token = "…"
name = "Steam Deck"
# Also load games whose saves Steam Cloud syncs (default: back them up only)
restore_steam_cloud_games = false
# How long a conflict question waits before the PC keeps its own state
question_seconds = 60
```

Everything else is set in the web UI and sent to the agent: the default mode and each game's mode
(*Settings*, a game's page), the game folders per PC (*Devices*) and the prefix of a game on a PC
(a game's page). The agent keeps the last settings it got, so it works the same while offline.

| Variable | |
|---|---|
| `SPIELSTAND_AGENT_HOME` | configuration and data below one folder instead (portable installs, tests) |
| `SPIELSTAND_QUIET_SECONDS` | how long save files must be quiet before a change is backed up (default 10) |
| `SPIELSTAND_MANIFEST` | a Ludusavi manifest file to use instead of downloading it (offline, tests) |
| `SPIELSTAND_LAUFZEIT_CONFIG` | Laufzeit's library file, if not in one of [its places](agent.md#where-it-looks-for-saves) (`SPIELSTAND_PREFIXR_CONFIG` still works) |
| `SPIELSTAND_STELLWERK_DIR` | Stellwerk's data folder, if not `~/.local/share/stellwerk-agent` |
| `SPIELSTAND_TRAY` | `0` leaves out the [tray icon](agent.md#the-tray-icon) |

## Limits

The server accepts 10 login attempts and 20 pairing attempts a minute from one address (an IPv6
network of 64 bits counts as one), and four times as many from all addresses together; further ones
get `429 Too Many Requests` until the minute is over. So someone who guesses on one PC does not lock
you out on another. The address is the one the connection comes from, not what a header such as
`X-Forwarded-For` claims: behind a reverse proxy everyone has the proxy's address and shares one
limit.

A request body is limited to 2 MiB, a PC's report about its games to 16 MiB, and a login, the first
setup and a pairing, which come before the server knows who asks, to 16 KiB; a larger one gets
`413 Payload Too Large`.

Uploads are limited to 4 GiB compressed; their decompressed size to what their manifest's files take,
and at most `SPIELSTAND_MAX_UNPACKED`.
The server checks each package against its manifest and rejects invalid uploads with HTTP 400
before publication.
