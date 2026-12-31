---
description: >-
  Install the Spielstand server with Docker or Podman, connect Google Drive and add PCs and the Steam Deck with one command.
---

# Installation

You set up the **server** once, one container on a machine that is always on (home server, NAS,
Raspberry Pi), and then the **agent**, one small program, on every PC you play on.

## 1. The server

=== "Docker Compose"

    ```yaml
    services:
      spielstand:
        image: tristanteu/spielstand:latest
        container_name: spielstand
        restart: unless-stopped
        ports:
          - "8467:8467"
        volumes:
          - ./data:/data
        environment:
          SPIELSTAND_PUBLIC_URL: http://homeserver:8467
          SPIELSTAND_MIRROR: gdrive:Spielstand
    ```

    ```bash
    mkdir -p data && sudo chown 1000:1000 data
    docker compose up -d
    ```

    The first line is needed once: the server runs as user 1000, and a folder Docker makes on its own
    belongs to root, so the server could not write into it.

=== "Podman Quadlet"

    Save as `~/.config/containers/systemd/spielstand.container`:

    ```ini
    [Container]
    Image=docker.io/tristanteu/spielstand:latest
    ContainerName=spielstand
    PublishPort=8467:8467
    Volume=spielstand-data:/data:Z
    Environment=SPIELSTAND_PUBLIC_URL=http://homeserver:8467
    Environment=SPIELSTAND_MIRROR=gdrive:Spielstand
    AutoUpdate=registry
    HealthCmd=spielstand-server health

    [Service]
    Restart=always

    [Install]
    WantedBy=default.target
    ```

    ```bash
    systemctl --user daemon-reload && systemctl --user start spielstand
    ```

Then open `http://homeserver:8467` and choose the password for the web UI.

- `SPIELSTAND_PUBLIC_URL` is the address your PCs reach the server under; it goes into the install command.
- The image runs on `amd64` and `arm64`, and is also on `ghcr.io/firsttris/spielstand`.
- Both files are in [`deploy/`](https://github.com/firsttris/spielstand/tree/main/deploy).

## 2. Google Drive as the offsite copy

The image contains [rclone](https://rclone.org). Set up a remote called `gdrive` once:

```bash
docker compose run --rm --entrypoint rclone spielstand config
```

Choose *Google Drive* and a scope:

- *drive.file* is enough for the mirror.
- The full *drive* scope is needed to take over Ludusavi backups that another program put on the Drive.

With `SPIELSTAND_MIRROR=gdrive:Spielstand` every new version is copied there within seconds;
*Settings → Data* shows when the mirror was last current. Any other rclone remote works the same way,
and so does a plain folder (`SPIELSTAND_MIRROR=/backup/spielstand`). The rclone configuration is in
`/data/rclone/rclone.conf`, inside the volume.

## 3. Every PC

In the web UI, **Devices → Add device** shows a command with a pairing code that is valid for 15
minutes. Run it in a terminal on the PC, as your normal user:

```bash
curl -fsSL http://homeserver:8467/install.sh | sh -s -- K7Q-2MX
```

It needs no root and works on Bazzite, SteamOS (Steam Deck desktop mode), Fedora, Ubuntu, Arch and
every other distribution with systemd:

1. puts `spielstand-agent` into `~/.local/bin`,
2. pairs the PC with the server and asks for a name ("Steam Deck", "Wohnzimmer-PC"),
3. sets up and starts the systemd user service `spielstand-agent`.

On a Windows PC, take the command under **Windows**: [Windows](windows.md).

> [!WARNING]
> **Plain `http` is not protected.** With an `http://` address, anyone on the way (in the same Wi-Fi,
> for example) can read a PC's token and its saves, and can change the install script and the agent it
> downloads, now and at every update; nothing is signed. That is fine only in a network you trust.
> Everywhere else put the server behind HTTPS (a reverse proxy) or a VPN and use that address when you
> add a PC.

The device shows up in the web UI right away; **Devices →** the gear (*Manage*) renames it. Its first
scan uploads every game with saves on that PC.

### Steam launch option (optional)

Without it, the agent notices a game ending within seconds and syncs then. With it, the newest state
is also loaded right before the game starts. In Steam: *Properties → Launch options*:

```
spielstand-agent launch %command%
```

## Updating

**The server:** pull the new image (`docker compose pull && docker compose up -d`; the Quadlet updates
itself with `podman auto-update`).

**The agents:** after a server update, **Devices** shows the old and the new version on every PC whose
agent is older.

- **Update** on a PC brings its agent to the server's version; the PC keeps its name and settings. The
  PC has to be online, with no game running.
- **Update … agents** at the top does this for all of them at once.
- **Update command** appears instead for an agent too old to update itself. Run the command it shows
  once on that PC, without a pairing code:

```sh
curl -fsSL http://homeserver:8467/install.sh | sh
```

Running the install command with a new pairing code does no harm either: a PC that is still paired
keeps its device and only gets a new token.
