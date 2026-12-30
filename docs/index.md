---
title: Game save sync for Linux PCs and the Steam Deck
description: >-
  Spielstand keeps the saves of every game the same on all your Linux PCs and the Steam Deck, with
  every version kept and nothing ever overwritten. Self-hosted, with a web UI; a Ludusavi alternative.
hide:
  - navigation
  - toc
---

<!-- The page to pass on: what Spielstand does, in pictures. Installing and the details are on the
     linked pages; the pictures come from the demo server with bun run screenshots in web/
     (development.md). The conflict and the overview exist light and dark, the other pictures are
     light only and serve both color schemes of this page. -->

<div class="showcase-hero" markdown>

<p class="showcase-kicker">Game save sync, self-hosted</p>

# Your saves, on every PC.

<p class="showcase-claim">Play on the living-room PC, then on the Steam Deck, then in the office, and pick up
where you stopped. Every version kept, nothing ever overwritten, one web UI for all your machines.</p>

[Get started](installation.md){ .md-button .md-button--primary } [Source on GitHub](https://github.com/firsttris/spielstand){ .md-button }

<p class="showcase-hinweis" markdown>Linux and Steam Deck, Ludusavi manifest, open source. [All pages at a glance](overview.md)</p>

</div>

<div class="showcase-shot showcase-shot--hero" markdown>
![Spielstand: Stardew Valley was played on two PCs; both states side by side to continue with, the versions from every device and what loading one changes](screenshots/hero.png#only-light){ width="1440" height="900" }
![Spielstand: Stardew Valley was played on two PCs; both states side by side to continue with, the versions from every device and what loading one changes](screenshots/hero-dark.png#only-dark){ width="1440" height="900" }
</div>

<div class="showcase-feature" markdown>
<div markdown>
<span class="showcase-kicker">Overview</span>

## Every game, on every PC, at a glance

Where each game was played last and whether every PC is current; one card with what needs you (a
choice between two states, an older save put back, an agent to update), a live view of which PC
plays what right now and which ones are behind.

[How syncing works](how-it-works.md)
</div>
<div class="showcase-shot" markdown>
![Overview of all games with the PC they were last played on and their sync status](screenshots/overview.png#only-light){ width="1440" height="900" loading="lazy" }
![Overview of all games with the PC they were last played on and their sync status](screenshots/overview-dark.png#only-dark){ width="1440" height="900" loading="lazy" }
</div>
</div>

<div class="showcase-feature showcase-feature--flip" markdown>
<div markdown>
<span class="showcase-kicker">Versions</span>

## Every save you ever had

A timeline per game with PC, play time and reason, drawn as a graph: a conflict is a fork from the
common ancestor. Name, keep and download versions, and load any
of them on any PC with a preview of the files that change.

[Versions](how-it-works.md#versions)
</div>
<div class="showcase-shot" markdown>
![Version timeline of a game with the files that change when loading it on a PC](screenshots/versions.png){ width="1440" height="1161" loading="lazy" }
</div>
</div>

<div class="showcase-feature" markdown>
<div markdown>
<span class="showcase-kicker">Safety</span>

## An older save over a newer one, undone

Before anything is written to a disk, what was there becomes a version of its own. When an older
save replaces a newer one on a PC, Spielstand notices and brings the newer one back with one click.

[Older saves over newer ones](how-it-works.md#older-saves-over-newer-ones)
</div>
<div class="showcase-shot" markdown>
![An alert: on one PC an older save replaced a newer one, with a button to bring the newer one back](screenshots/overwritten.png){ width="1440" height="900" loading="lazy" }
</div>
</div>

<div class="showcase-feature showcase-feature--flip" markdown>
<div markdown>
<span class="showcase-kicker">Finding saves</span>

## Where every PC keeps the save

The Ludusavi manifest for thousands of games: Steam, Heroic, Lutris, Faugus and Wine prefixes, one per game
too. Each game's page says where every PC keeps its save and why one is not in step.

[Where it looks for saves](agent.md#where-it-looks-for-saves)
</div>
<div class="showcase-shot showcase-shot--unten" markdown>
![Where each PC keeps a game's save, in its own Wine prefix, and whether it is current](screenshots/locations.png){ width="1440" height="1553" loading="lazy" }
</div>
</div>

<div class="showcase-feature" markdown>
<div markdown>
<span class="showcase-kicker">Devices</span>

## A new PC in one command

**Devices → Add device** shows a command with a pairing code; run it on the PC as your normal user.
The devices page shows which PC is online, what it plays and updates its agent. A PC that has not
sent anything for about five minutes counts as offline.

[Installation](installation.md)
</div>
<div class="showcase-shot" markdown>
![Pairing a new PC with a one-line install command](screenshots/pairing.png){ width="1440" height="900" loading="lazy" }
</div>
</div>

<div class="showcase-center" markdown>

<span class="showcase-kicker">Games</span>

## More than Steam

</div>

<div class="showcase-cards" markdown>
<div markdown>
**Steam launch option**

`spielstand-agent launch %command%` loads the newest state right before a game starts.
[The agent](agent.md#the-steam-launch-option)
</div>
<div markdown>
**Switch emulators**

Eden, Citron, yuzu, Suyu, Sudachi and Ryujinx: one game per title across emulators and profiles.
[Switch emulators](emulators.md)
</div>
<div markdown>
**Custom games**

What the manifest lacks, added in the web UI, on the command line, or found by Claude Code.
[Custom games](custom-games.md)
</div>
<div markdown>
**Coming from Ludusavi**

Simple and differential backups, folders and ZIPs, also from Google Drive, become versions.
[Coming from Ludusavi](ludusavi.md)
</div>
</div>

<div class="showcase-center" markdown>

## And why Spielstand?

<p class="showcase-claim">One server with every version in the middle, instead of each PC syncing a shared folder on its own.</p>

</div>

<div class="showcase-cards showcase-cards--sechs" markdown>
<div markdown>
**One source of truth**

PCs never write to a shared folder and never overwrite each other.
</div>
<div markdown>
**Nothing to remember**

The agent backs up after every session and brings the other PCs up to date.
</div>
<div markdown>
**Conflicts, not guesses**

Played on two PCs without a sync? Both states are kept and you choose. [Conflicts](how-it-works.md#conflicts)
</div>
<div markdown>
**Offsite copy**

Every version mirrored to Google Drive or any rclone remote. [Backup and recovery](recovery.md)
</div>
<div markdown>
**Tested hard**

A property-based simulation plays thousands of random histories and checks no save is ever lost.
</div>
<div markdown>
**Open source**

AGPL-3.0, German and English, light and dark. [Development](development.md)
</div>
</div>

<div class="showcase-hero" markdown>

## Your saves. <span class="showcase-akzent">Every PC.</span>

<p class="showcase-claim">The server is one container for amd64 and arm64; try it, then add your PCs under
Devices:</p>

```bash
docker run -d -p 8467:8467 -v spielstand:/data tristanteu/spielstand
```

[Install](installation.md){ .md-button .md-button--primary } [Source on GitHub](https://github.com/firsttris/spielstand){ .md-button }

</div>
