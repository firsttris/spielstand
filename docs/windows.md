---
description: >-
  Run the Spielstand agent on Windows: install it, what it syncs between Windows and Linux PCs and what differs.
---

# Windows

A Windows 10 or 11 PC (64 bit) can share its saves with your Linux PCs and the Steam Deck: play on
the Deck through Proton, go on at the Windows desktop.

> [!WARNING]
> **New, and not yet used on many PCs.** The Windows agent is tested automatically, but without a
> launcher or a real game. As on Linux ([the rules](how-it-works.md)), it backs up what is on the disk
> before it writes, and every version stays on the server. To be careful, set the PC to
> [Back up only](how-it-works.md#modes-sync-or-back-up-only) for the first days, and
> [tell us](https://github.com/firsttris/spielstand/issues) what you find.

## Install

In the web UI, **Devices → Add device → Windows** shows the command with a pairing code. Run it in
PowerShell, as your normal user:

```powershell
& ([scriptblock]::Create((irm http://homeserver:8467/install.ps1))) K7Q-2MX
```

It needs no administrator rights:

1. puts `spielstand-agent.exe` into `%LOCALAPPDATA%\Programs\Spielstand`,
2. pairs the PC with the server and asks for a name,
3. starts the agent, without a window, now and whenever you sign in (an entry of your user under
   `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`).

Updates come from the web UI as on Linux, or from the same command without a code.

### Steam launch option (optional)

To load the newest state right before a game starts, set in *Properties → Launch options*:

```
"%LOCALAPPDATA%\Programs\Spielstand\spielstand-agent.exe" launch %command%
```

If Steam does not find it, write the folder out; the install script shows the whole line.

## Which saves go where

A Windows game's save has the same path on Windows and in a Proton prefix, so it is the same save:

| On Windows | In a prefix |
|---|---|
| `C:\Users\<you>\AppData\Roaming\Hades` | `drive_c/users/steamuser/AppData/Roaming/Hades` |
| `C:\Users\<you>\Documents\My Games\…` | `drive_c/users/steamuser/Documents/My Games/…` |
| `C:\ProgramData\…`, `C:\Users\Public\…` | `drive_c/ProgramData/…`, `drive_c/users/Public/…` |

Saves in a launcher's own folder (Steam's `userdata`, a game's folder in a Steam library) match as
between two Linux PCs.

### States that cannot be loaded

The game's page says so; they are backed up all the same:

- **The Linux version of a game** often keeps its saves elsewhere (`~/.config/…`) and in another form.
  To share them, use the Windows version through Proton on Linux.
- **A file name Windows does not allow** (`a:b`, `CON`), or two names that differ only in upper and
  lower case.
- **A save on another drive** (`D:\Games\…`) outside of a launcher's folder belongs to this PC only.

## What is different

- There is no tray icon. Notifications, questions included, come as Windows notifications.
- Switch emulators are not looked for.
- The agent keeps its files in `%LOCALAPPDATA%\spielstand` and its pairing in `%APPDATA%\spielstand`.
- The program is not signed with a certificate Windows knows, so a virus scanner may ask about it.

## Remove

```powershell
Remove-ItemProperty HKCU:\Software\Microsoft\Windows\CurrentVersion\Run Spielstand
Stop-Process -Name spielstand-agent
Remove-Item -Recurse "$env:LOCALAPPDATA\Programs\Spielstand"
```

The saves stay where they are, and so does the history on the server.
