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
| `SPIELSTAND_AGENT_DIR` | `/usr/share/spielstand/agent` | agent binaries served at `/download/agent/<arch>` |
| `SPIELSTAND_SECURE_COOKIES` | `false` | set `true` behind HTTPS |
| `SPIELSTAND_SWITCH_TITLES` | titledb's `US.en.json` | names of Switch titles the emulator did not give: a URL or a file, loaded weekly; empty turns it off |
| `RCLONE_CONFIG` | `/data/rclone/rclone.conf` | in the image |
| `RUST_LOG` | `info` | log level |

### Commands

```bash
spielstand-server serve                       # the default
spielstand-server import-ludusavi <source>    # folder or rclone remote
spielstand-server restore-from-mirror         # rebuild an empty server from SPIELSTAND_MIRROR
spielstand-server reset-password <password>   # and end all sessions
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
| `SPIELSTAND_PREFIXR_CONFIG` | Prefixr's library file, if not in `~/.config/com.tristan.prefixr/` |
| `SPIELSTAND_STELLWERK_DIR` | Stellwerk's data folder, if not `~/.local/share/stellwerk-agent` |
| `SPIELSTAND_TRAY` | `0` leaves out the [tray icon](agent.md#the-tray-icon) |

## Limits

The server accepts 10 login attempts and 20 pairing attempts a minute; further ones get
`429 Too Many Requests` until the minute is over.

Uploads are limited to 4 GiB compressed; their decompressed size to what their manifest's files take,
and at most `SPIELSTAND_MAX_UNPACKED`.
The server checks each package against its manifest and rejects invalid uploads with HTTP 400
before publication.
