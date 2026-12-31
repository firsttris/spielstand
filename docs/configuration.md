---
description: >-
  Every setting of the Spielstand server and agent: environment variables, notifications, cover art and offsite copy.
---

# Configuration

## Server

Set an environment variable, or the matching command-line flag (e.g. `--public-url`; for
`SPIELSTAND_DATA` it is `--data-dir`).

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
| `SPIELSTAND_COVERS` | `true` | [cover art](#cover-art); `false` contacts neither Steam, GitHub nor SteamGridDB for it |
| `SPIELSTAND_STEAMGRIDDB_KEY` | – | your [SteamGridDB](#covers-from-steamgriddb) API key, or enter it in the web UI |
| `SPIELSTAND_STEAM_IDS` | Ludusavi's `manifest.yaml` | which Steam app a game is: the Ludusavi manifest as a URL or a file, loaded weekly |
| `RCLONE_CONFIG` | `/data/rclone/rclone.conf` | in the image |
| `RUST_LOG` | `info` | log level |

### Cover art

The server downloads each game's cover once from Steam into `<data>/covers`; your browser never
contacts Steam.

- A game without a cover gets a coloured tile with its initials, unless
  [SteamGridDB](#covers-from-steamgriddb) has one.
- `SPIELSTAND_COVERS=false` downloads nothing; covers already fetched are still shown.
- A server without internet shows tiles.
- Covers are not in the [mirror](recovery.md#what-the-mirror-holds): a rebuilt server fetches them again.
- The pictures belong to their publishers and artists and are only shown to you.

<details>
<summary>How covers are found and how often</summary>

The server takes the game's Steam id from the
[Ludusavi manifest](https://github.com/mtkennerly/ludusavi-manifest) and asks Steam where the cover
is: at most one picture a second and 100 games per round. A game Steam has no cover for is asked
again after 30 days.

</details>

#### Covers from SteamGridDB

[SteamGridDB](https://www.steamgriddb.com/) has covers for what Steam lacks: Switch games, custom
games, games only on GOG, Epic or elsewhere. It needs your own API key:

1. Sign in on steamgriddb.com (free; with a Steam account).
2. **Preferences → API** (`https://www.steamgriddb.com/profile/preferences/api`): copy the key.
3. In Spielstand, **Settings → Games → Covers from SteamGridDB**: paste it and save. Or set
   `SPIELSTAND_STEAMGRIDDB_KEY`; the web UI then shows that and cannot change it.

To fix a cover by hand, open the game:

- **Game settings → Choose cover** searches SteamGridDB, also by another name. The cover you click
  stays.
- **Remove cover** brings the tile back for good.
- **Automatic again** undoes either.

![Choosing a cover from SteamGridDB](screenshots/cover-picker.png)

> [!IMPORTANT]
> SteamGridDB gets your key and the **names of your games** (or their Steam ids) for the games Steam
> has no cover for. Nothing about your saves or devices.

The key stays on the server: not shown again, not logged, not in the
[mirror](recovery.md#what-the-mirror-holds). Your browser gets pictures only from the server.

<details>
<summary>How a game is matched</summary>

- SteamGridDB is asked only for a game Steam has no cover for.
- At most one request a second and 100 games per round; a game it has nothing for is asked again
  after 30 days. A refused key is not used until you enter another.
- Only still PNG, JPEG and WebP pictures in portrait (600×900) up to 4 MB are kept.
- A game with a Steam id is looked up by it, any other by its name (a Switch game by the name of its
  title, never the title id). The name must match, ignoring case, spaces and punctuation, and exactly
  one game on SteamGridDB must have it. Else the tile stays.

</details>

Spielstand is not affiliated with SteamGridDB.

### Notifications

Get a message when something needs you while no page is open. Under **Settings → General →
Notifications**, give the server an address to write to when

- a [conflict](how-it-works.md#conflicts) waits for you,
- another program [put an older save over a newer one](how-it-works.md#older-saves-over-newer-ones),
- the offsite copy has failed for an hour,
- a PC has not connected for three weeks.

Each is told once, and again only when it happens again; what is new within a minute comes in one
message. A message that does not arrive is sent again until it does. With `SPIELSTAND_PUBLIC_URL`
set, it links to the page that settles it.

#### ntfy or a webhook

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

- `kind` is `conflict`, `overwritten`, `mirrorFailing` or `deviceAbsent`.
- `url` can be `null`; the first message, which tests the address, has no `notices`.
- An address that only redirects (e.g. `http://` to `https://`) is refused; enter the one it leads to.

Messages use the language the web UI had when you entered the address and carry the names of your
games and PCs. The address stays on the server: it is not shown again and not in the
[offsite copy](recovery.md), so enter it again after a restore.

### Commands

```bash
spielstand-server serve                       # the default
spielstand-server import-ludusavi <source>    # folder or rclone remote
spielstand-server restore-from-mirror         # rebuild an empty server from SPIELSTAND_MIRROR
spielstand-server reset-password <password>   # 8+ characters; ends all sessions and unused pairing codes
spielstand-server health                      # for the container health check
```

### Behind a reverse proxy

Spielstand needs WebSockets on `/api/agent/ws`. Set `SPIELSTAND_PUBLIC_URL` to the outside address,
which the install and update commands in the web UI then show, and `SPIELSTAND_SECURE_COOKIES=true`
when it is served over HTTPS.

A PC paired under one address updates and pairs again under another one of the same host without
becoming a second device.

#### A proxy with its own certificate authority

For a name like `spielstand.home`, a proxy usually signs with its own CA (Caddy's `tls internal`),
which no PC trusts yet. The agent uses the system's certificates, like curl and the browser, so
trust that CA once on every PC, as root:

| System | |
|---|---|
| Fedora, Bazzite | `sudo cp root.crt /etc/pki/ca-trust/source/anchors/caddy-local.crt && sudo update-ca-trust` |
| Debian, Ubuntu | copy it to `/usr/local/share/ca-certificates/caddy-local.crt`, then `sudo update-ca-certificates` |
| SteamOS, Arch | `sudo trust anchor --store root.crt` |

Caddy keeps `root.crt` in its data folder under `pki/authorities/local/root.crt` (in the container
usually `/data/caddy/pki/authorities/local/root.crt`). Then set
`SPIELSTAND_PUBLIC_URL=https://spielstand.home` and run the install command shown under **Devices**
once on each PC; it stays the same device.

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

Everything else is set in the web UI and sent to the agent, which keeps it for offline use: the
default mode and each game's mode (*Settings*, a game's page), the game folders per PC (*Devices*) and
a game's prefix on a PC (a game's page).

| Variable | |
|---|---|
| `SPIELSTAND_AGENT_HOME` | configuration and data below one folder instead (portable installs, tests) |
| `SPIELSTAND_QUIET_SECONDS` | how long save files must be quiet before a change is backed up (default 10) |
| `SPIELSTAND_MANIFEST` | a Ludusavi manifest file to use instead of downloading it (offline, tests) |
| `SPIELSTAND_LAUFZEIT_CONFIG` | Laufzeit's library file, if not in one of [its places](agent.md#where-it-looks-for-saves) (`SPIELSTAND_PREFIXR_CONFIG` still works) |
| `SPIELSTAND_STELLWERK_DIR` | Stellwerk's data folder, if not `~/.local/share/stellwerk-agent` |
| `SPIELSTAND_TRAY` | `0` leaves out the [tray icon](agent.md#the-tray-icon) |

## Limits

| What | Limit | Past it |
|---|---|---|
| Login attempts from one address | 10 a minute | `429 Too Many Requests` |
| Pairing attempts from one address | 20 a minute | `429 Too Many Requests` |
| Request body | 2 MiB | `413 Payload Too Large` |
| A PC's report about its games | 16 MiB | `413 Payload Too Large` |
| Login, first setup, pairing | 16 KiB | `413 Payload Too Large` |
| Upload, compressed | 4 GiB | |
| Upload, decompressed | what its manifest's files take, at most `SPIELSTAND_MAX_UNPACKED` | |

All addresses together get four times the attempts of one. An IPv6 network of 64 bits counts as one
address.

> [!NOTE]
> Behind a reverse proxy, everyone has the proxy's address and shares one limit: the server takes the
> address of the connection, not `X-Forwarded-For`.

Each uploaded package is checked against its manifest; an invalid one is rejected with HTTP 400
before it is published.
