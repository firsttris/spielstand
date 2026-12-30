---
description: >-
  Add games Spielstand does not find on its own, by hand in the web UI or on the command line, or let Claude Code propose them.
---

# Custom games and Claude Code

Spielstand finds the saves of over 10,000 games on its own. For the rest (a small indie game, an
unusual folder, a save the manifest does not know yet) you add a **custom game**: a name and the paths
of its saves. Do it [in the web UI](#in-the-web-ui), [on the PC](#from-a-pc-proposals) or let
[Claude Code](#with-claude-code) find the paths.

## A custom game

The paths use the placeholders of [Ludusavi's manifest](ludusavi.md), so that they fit every PC:

| Placeholder | Is |
|---|---|
| `<home>` | the home folder |
| `<xdgData>`, `<xdgConfig>` | `~/.local/share`, `~/.config` |
| `<winAppData>`, `<winLocalAppData>`, `<winLocalAppDataLow>` | `AppData/Roaming`, `AppData/Local`, `AppData/LocalLow` in every known Wine prefix |
| `<winDocuments>`, `<winPublic>`, `<winProgramData>`, `<winDir>` | the other Windows folders in a prefix |
| `<base>` | the game's install folder |

`*` and `**` match any name after the first folder: `<xdgData>/Indie/saves/*.sav`.

A custom game is a **new game**, or it **adds places to a game of the manifest** (say, one that keeps
its saves somewhere else on your PC). It is versioned and synced like every other game; the web UI
says *Custom game* where it was found.

### Paths that are refused

- A path must start with a placeholder followed by a named folder (`<home>/*` is refused) and may not
  contain `..`.
- It may not reach folders with keys or passwords (`~/.ssh`, `~/.gnupg`, the keyrings, Spielstand's
  own folders) or places programs start from by themselves (`~/.bashrc`, `~/.config/autostart`,
  systemd's folders): neither by name, nor by a pattern that could match them
  (`<home>/.local/share/key*`, `<home>/.config/<game>`), nor as a folder above them (`<home>/.local`).

The agent never backs up or writes such a file, whatever path or version names it.

## In the web UI

**Settings → Games → Custom games** lists them. What you add or change there applies on every PC within
seconds. The name cannot be changed, as the versions belong to it.

## From a PC: proposals

Try the paths first, then propose the game:

```bash
spielstand-agent custom add --name "Indie Game" --path "<xdgData>/IndieGame/saves" --dry-run
```

`--dry-run` changes nothing: it lists the files that match and how each would be stored. Without it,
the game is proposed. That is refused when the paths match no file (`--allow-empty` allows it), more
than 10,000 files or 1 GB, or a file another game already backs up.

For a game the manifest already knows whose saves lie elsewhere on this PC, add `--extend`:

```bash
spielstand-agent custom add --extend --name "Known Game" --path "<winLocalAppData>/Studio/Game/saves" --dry-run
```

Without `--extend`, a PC can only propose **games nobody knows yet**: the name may not be in the
manifest or have versions from another PC.

### Take a proposal over

A proposal applies **only on the PC that made it, and only as a backup**; the game's page says so. To
use it on every PC, choose **Settings → Games → Custom games → Take over for every PC**.

- You take over what the page showed. If the PC has changed its proposal since, the new paths are
  shown first.
- Until then nothing from unapproved paths reaches other PCs: they don't know a new game, and with
  `--extend` the PC's uploads never advance the game's current state.
- So a PC, or whoever holds its token, can never make other PCs back up files it chose.

`spielstand-agent custom list` shows the custom games in effect on the PC, `spielstand-agent custom remove`
withdraws a proposal. One that applies everywhere is changed or removed in the web UI.

## With Claude Code

The agent comes with a [skill](https://code.claude.com/docs/en/skills) for
[Claude Code](https://claude.com/claude-code):

```bash
spielstand-agent skill install    # writes ~/.claude/skills/spielstand/SKILL.md
```

Then start Claude Code on the PC and ask, for example: *"I play Eden and a few indie games. Check
which of my saves Spielstand does not back up yet."* It tries paths with `--dry-run` and asks before it
proposes a game.

The service keeps an installed skill up to date with the agent, replacing changes you made to the file.
It never installs one unasked. A skill installed elsewhere with `--dir` is not updated: run
`skill install --dir …` again after an update.

### Commands for assistants and scripts

`games`, `explain`, `custom list` and `custom add` take `--json`.

| Command | |
|---|---|
| `spielstand-agent games --json` | every game the PC has something to do with: where the saves are, how they were found, the mode, what is unclear |
| `spielstand-agent explain GAME --json` | one game: every save file, how it is stored, why it is synced or only backed up, whether the PC is up to date |
| `spielstand-agent custom add … --dry-run --json` | what a custom game would back up |
| `spielstand-agent choose GAME PATH` | the game's Wine prefix on this PC, when several fit (for a Switch game: which emulator's save it is) |
| `spielstand-agent backup-only GAME` | back a game up only, on every PC |

A PC may decide only what concerns itself or is safe: proposals, its own prefix choice and switching a
game to *back up only*. Switching back to *Sync*, taking a proposal over, loading versions and
resolving conflicts stay in the web UI.
