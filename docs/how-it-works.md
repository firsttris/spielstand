---
description: >-
  How Spielstand syncs saves: versions, the rules that keep them safe, conflicts, older saves over newer ones and retention.
---

# How syncing works

Spielstand keeps your saves the same on every PC, built around one rule: **no save is ever lost**,
whatever the order in which PCs go on and off, games run and networks fail.

## Versions

Every backup of a game is a **version**: a compressed package of the save files, identified by its
content, with:

- the PC and the time,
- the reason (after a session, before a restore, …),
- the version it was based on (its *parent*).

The saves in a version are never changed. A game's history is a tree of versions; its
**current state** (*head*) is the newest version every PC should have.

A PC backs up on its own. Before something risky, *Back up now* next to a PC on the game's page does
it at once; without a change since the last backup there is no new version.

![The versions of a game, from every PC](screenshots/versions.png)

## Paths on every PC

A version names its files the same way on every PC, relative to the home folder or a store's library
(`<home>/…`, `<root:steam>/…`). So it loads on a PC with another user name or library location.

A home folder reached through a link counts as the home folder. Fedora Atomic (Silverblue, Kinoite,
Bazzite) keeps the homes in `/var/home` and links `/home` to it, so `/home/tristan/.bs5` and
`/var/home/tristan/.bs5` are both `<home>/.bs5`.

### Names a version keeps

A file keeps its name: once it is in a version, every PC with that version goes on calling it so, even
where it would be named differently today.

<details>
<summary>Upper and lower case, linked folders, two places</summary>

- **Upper and lower case.** In a Wine prefix, as on Windows, `My Games` and `my games` are the same
  folder, and saves are loaded into the one that is there, however it is spelled.
    - A prefix with both spellings: only you know which one the game uses. The game shows both places,
      and nothing is backed up or loaded for it until you moved one of them away.
    - Only if one folder has everything that is in the other, with the same content, the fuller one
      counts.
    - A version that has both spellings is not loaded on a PC that has the folder once, as the game
      would read only a part of it; the message says what to do.
- **A game folder added later.** Saves below it keep their names, so older versions still load.
- **Linked folders.** Plain Wine links a profile's `Documents` to the one in your home. Saves found
  through the link are named by their place in the prefix, where a PC with Proton or Windows has them.
  Histories that name them `<home>/Documents/…` keep those names: a PC reads them as the documents of
  the game's prefix. They mean the home if the version has files in the prefix's documents as well, or
  the game has saves in the home's documents on that PC. If the agent does not know the game's prefix,
  it asks.
- **Two places.** A native game saves in the home's documents, its Windows version in a prefix.
    - A PC with both backs up both, each under its own name, and a version puts each back where it was.
    - If the home's save goes and the game begins anew in the prefix (or the other way round), it does
      not follow on the save that went: the web UI asks which one counts. Files moved without a change
      are no question.
    - A prefix you chose gets what is loaded. A save in the home that only another prefix links to is
      backed up as well, and goes to the trash when a version without it is loaded.
    - If after a load a save is not where it was written, the load is undone.

A PC where a game is new takes the names from the current version. Only a save made there without the
server, before it ever had one of the versions, can look like another state although the files are the
same. An older save that another program put back is recognised also under the other names it may
have had.

</details>

## The safety rules

1. **Back up before writing.** What is on the disk is stored as a version of its own (*saved before
   loading*) before the agent writes there. What no version has yet is uploaded first; offline it waits
   in the agent's outbox.
2. **Write atomically.** A load either happens completely or not at all.
    - A version whose file list does not match its hash is refused.
    - Files are written next to the old ones, checked, and only then renamed into place, and only if
      the disk still holds what was just backed up; otherwise the agent decides anew.
    - Files the version does not have go to the agent's trash (kept for 30 days), and so does a file in
      a target's place that is in no version.
    - If anything fails, the previous state is put back.
3. **Decide by ancestry, never by clocks.** Each PC remembers which version it last had (its *base*)
   and what its saves looked like then:

    | On the PC | On the server | What happens |
    |---|---|---|
    | unchanged | unchanged | nothing |
    | unchanged | a newer version | the PC loads it (*fast-forward*) |
    | changed | unchanged | the PC uploads its state, it becomes the current one |
    | changed | a newer version | **conflict**: both are kept, you choose |

    What a game writes next to its saves [is no progress](#what-is-no-progress) and does not count as a
    change.

4. **The server moves the current state only by compare-and-swap.** An upload becomes the current state
   only if the version it is based on is still the current one. Of two PCs uploading at the same moment,
   the second becomes a *branch*; neither overwrites the other.
    - The saves count, not the version's name: an upload with the same saves as the current state makes
      no conflict, so PCs that got the same saves another way (copied) are not asked to choose.
    - An upload whose parent holds the current state's saves continues the current state.
    - The web UI follows the same rule: if a PC uploaded since the page was shown, a choice or a load is
      refused and the page shows the new state.
5. **A running game is never touched.** The agent sees running games (also under Proton) and loads
   nothing while one runs, checking again right before it writes. The web UI shows which PC is playing
   what.
6. **One at a time.** Only one of the service, the launch option and the command line works on a game
   at a time. A game started through the launch option waits for a write that has begun, but after
   20 seconds it starts with the state on the PC.

### What is no progress

Some files in a save folder say nothing about how far you got. They are backed up and loaded with the
saves, but:

- **Logs, crash reports and usage statistics** (`*.log`, the folders `crashpad` and `backtracedb`, the
  `tracking` folder of Gameloft's games) make no new version on their own, and a state that differs in
  nothing else is the same one. They are in the next version with a changed save. If a game has only
  such files, they count like any other.
- **Settings** make a new version and reach the other PCs. But if two states differ in nothing except
  settings (and files as above), nobody has to choose: the PC loads the current state. Settings are the
  files the Ludusavi manifest lists only as `config`; in doubt a file is a save.

The PC's own files are kept as a version before such a load, too. In backup mode nothing is loaded;
the state is stored as a version, without a conflict.

### After a crash or a power cut

The service, or a game started through the launch option, whichever comes first, puts the previous
state back, also without the server.

- If you played on since, that state stays, a notification says so, and it is backed up like any other.
- If the load had changed only a part of the files and the others are on a drive that is not there now,
  the game waits for the drive.

### Offline and after a rebuild

- A state that still waits for its upload counts as newer than what the server has: nothing is loaded
  over it until it has arrived.
- So does a state the server had confirmed and then lost, because it was
  [rebuilt](recovery.md#rebuilding-a-lost-server) from a mirror or backup that ends earlier. The PC
  uploads it again, and if the server has another state, you choose. If several PCs have it, it stays
  on all of them until then.
- A lost state that is no longer on the disk either (you played on from it offline, or another program
  replaced it) comes from the PC's cache of packages (30 days). It becomes a version again, never the
  current state or one to choose.
- One case cannot be told apart: if you had just started over and the new save is byte for byte an old
  one, the PC follows the current state. Load the new game by hand.

## Modes: sync or back up only

Each game has a mode. New games get the default mode from the settings; *Game settings* on a game's
page changes it.

| Mode | What it does |
|---|---|
| **Sync** | every PC follows the current state (the four cases above) |
| **Back up only** | every change is backed up as a version right away, nothing is written to a disk on its own; loading by hand from the web UI still works |

Use *Back up only* while another program still syncs the saves, or for a game you play on one PC and
want versions of.

A game set to *Sync* is still only backed up, and the web UI says so on that PC's row:

- on a PC whose save lies in a folder that [another program](#other-sync-programs) keeps in step,
- on the PC that proposed a [custom game](custom-games.md#from-a-pc-proposals), until it is taken over
  in the web UI.

*Game settings → Hide* takes a game out of the lists. Its saves are treated as before, and a conflict
or an overwritten save still shows up under *Needs you*.

## Loading a version

*Load this version* on a game's page sends the version to a connected PC. The PC first backs up what it
has, then writes the version.

- Before you click, the page lists the files the load replaces, adds or removes on that PC (unchanged
  ones are folded into one line), or says that it does not know what the PC has (a save it never synced).
- The version and PC shown stay put while PCs upload, connect and disconnect.
- The button is disabled, with the reason, while the PC is offline or plays the game.

Loading means *continue from here*: the version becomes the current state, and what you play next
builds on it.

- In *Sync* mode every other PC follows it, each backing up its own state first.
- In *Back up only* mode only the chosen PC changes.
- What the PC had and could not upload yet arrives later as a version only: the loaded one stays
  current, without a conflict. (A server older than the agent treats it like any upload.)

## Older saves over newer ones

A sync tool, a copy by hand or a cloud restore can put an older save over a newer one. The agent
notices when a PC's saves turn into a version the server knows that does not descend from what the PC
last had. Then:

- the change is recorded as a version, so nothing is lost,
- an alert appears on the game's page and under *Needs you*: *on PC X the state from … was replaced by
  an older one*,
- in *Sync* mode the older state does not become the current one; the PC catches up again.

The server checks this too, for a PC that was offline, also if the older version was
[removed](#retention) in the meantime.

![An older save over a newer one](screenshots/overwritten.png)

### Getting the newer state back

The alert offers to load the newer state back onto that PC, or to dismiss it.

- If the current state builds on the newer one (another PC played on), that PC gets the current state.
- Otherwise the newer state becomes the current one, like any [version you load](#loading-a-version).
  The page asks first if it replaces a state that does not build on it, or settles an open conflict.

The alert goes away once the PC holds the newer state again, or a state built on it.

### Going back on purpose

- **You load an old version.** It is the current state from then on.
- **You start over**, and the new game's first save is byte for byte an old one. What a play session
  leaves behind counts as progress. Only if the service notices the file while the game is still
  running does it look like an old save put back: dismiss the alert, and choose the new game when the
  page asks which state counts.

If you play on from an older save put back while the PC was offline, the page asks as well: both
states are kept.

> [!WARNING]
> The saves of an imported version are not recognised as older ones. If another program puts them back,
> they become the current state; the newer one stays in the history.

## Games in Wine prefixes

Most Windows games under Linux keep their saves inside a Wine prefix
(`<prefix>/drive_c/users/<name>/…`). Spielstand stores them relative to the prefix and Windows profile,
so the Steam Deck's prefix on the SD card and the desktop's in `~/Games` hold the same save. A
[Windows](windows.md) PC counts as the inside of one prefix and shares these saves too.

In a prefix, the profile `steamuser` is used, otherwise the only profile there is. If the same save
lies in two profiles (plain Wine and Proton), the one in that profile is backed up and loaded; the
other one stays where it is.

### Which prefix is used

The first that applies:

1. the prefix chosen for that PC on the game's page,
2. the one [Laufzeit](agent.md#where-it-looks-for-saves) game of that name,
3. the prefix the saves are in right now,
4. the prefix the version came from, if the same path exists here.

If several prefixes could fit, nothing is written: the game's page asks which one, and the overview
lists the game under *Needs you*. Once the game's own prefix (1 or 2) holds saves, saves of the game
in other prefixes (one it moved out of) are neither backed up as its state nor overwritten.

![Where each PC keeps a game's save](screenshots/locations.png)

## What the overview says

*Needs you* lists what only you can settle:

- open [conflicts](#conflicts),
- an older save put over a newer one,
- a game that loads nothing on a PC until you choose its prefix or emulator, start it once in the
  emulator, or look at why loading failed,
- a failing offsite copy,
- agents to update.

The card shows how many there are. It starts unfolded with an open conflict, otherwise folded, and the
browser remembers how you left it.

Not listed are:

- a PC that merely holds another state than the current one: it catches up on its own, or is meant to
  differ (*Back up only*),
- a PC that does not have the game: no launcher, Laufzeit or emulator there knows it and it never had
  saves of it. The game's page says so, and still takes a prefix if the game is there after all.

While not every PC is current, the overview says how many games are not, instead of *Everything in
sync*.

## When a place is missing or unclear

The agent does not guess: what it cannot see is not gone. In these cases it backs up and loads nothing
for the game on that PC, and the game's page, the tray icon and `spielstand-agent explain` say why:

| Case | What happens, what helps |
|---|---|
| The assigned prefix (1 or 2 above) is not there, e.g. its drive is not mounted | A save in another prefix does not stand in. If it is gone for good, choose a new one on the game's page. |
| A save belongs into the game's folder in a Steam library, but the game is in none here | A PC that never had saves of it counts as not having the game; nothing is asked. With several libraries the save goes where the game is; a leftover folder in another one stays. |
| The same save lies in two libraries with different contents | Only if Steam's records do not say which one the game is in. |
| A folder of the saves, or on the way to them, cannot be read (no permission, failing drive, unreachable network folder) | Its files do not count as deleted. Shown when a backup fails twice in a row, as any other backup failure. |
| A save's name is not valid UTF-8 | The message names the file; rename it and the backup goes on. |
| The manifest names no places any more for a game this PC keeps in step | See [Games the manifest renames or drops](ludusavi.md#games-the-manifest-renames-or-drops). |

The agent also remembers where a game's saves were. If that place is gone and it finds other saves
elsewhere (an old prefix after the new one was deleted, or only a part while a drive is missing), it
backs them up as a state of their own: a [conflict](#conflicts) for you to decide, never on its own the
current state. If the saves simply moved, nothing is asked.

## A new PC

A new PC follows every game it has installed (found by a launcher, Laufzeit or a prefix chosen in the
web UI), also without saves yet: it loads the current state as soon as it knows where the saves go.

## Other sync programs

Two programs that sync the same save files fight each other, so the agent checks every save folder.

- **Syncthing**: a game whose save lies in a Syncthing folder and is not excluded in its `.stignore` is
  only backed up on that PC; the web UI shows the folder and why.
    - Where a link leads counts.
    - With saves in several Syncthing folders, each must leave them out.
    - A new PC is checked before the first load: the state waits until the folder leaves it out.
- **[Stellwerk](https://github.com/firsttris/stellwerk)**: Spielstand writes the save folders of every
  game it synchronizes to `~/.local/share/stellwerk-agent/ignore.d/spielstand.list`, also of one not
  loaded here yet. Stellwerk leaves them out, so it syncs the game and the prefix, Spielstand the saves.

## Conflicts

A conflict happens when a game was played on two PCs without a sync in between, for example on the
Steam Deck in the garden without Wi-Fi. Both states are stored.

The web UI shows them side by side, measured from the state both grew from (their *common ancestor*):

- when, why and on which PC each was saved,
- how long was played on each side since then, in how many versions,
- which files each side changed, added or removed, with their sizes, and which file both sides changed
  differently (only one of those changes can be kept).

Without a known common ancestor (removed by [retention](#retention), imported history, or one side is
a PC's first state) the states are only compared with each other.

**Choosing one makes it the current state.** The other stays a version you can load any time. Until you
chose, none is called the current one.

- Open conflicts are listed under *Needs you*; the game's versions show each as a fork from the common
  ancestor.
- A PC that plays on stays one side: its newest state is the one to choose.
- If the saves of one side become current another way, the conflict closes by itself.
- So does a conflict [about settings or logs only](#what-is-no-progress), at the next sync of the PC
  whose state waits.

![Choosing between two states of a game](screenshots/conflict.png)

### Keep both

If each PC changed *other* files (two people, each on their own save slot or farm), **Keep both** makes
a new version with every file from the PC that changed it. It becomes the current state, every PC loads
it after backing up its own, and both earlier states stay versions.

- Offered only when no file was changed on both sides, both sides changed something and at least one
  file is left.
- It happens only when you click it.

> [!WARNING]
> Some games keep one file over all their slots (an index), and a state put together from two PCs may
> then not fit. If in doubt, choose one state.

The new version has two parents, so a PC whose saves another program later replaces with it counts as
having moved forward, not back.

### Avoiding conflicts

- **Through the launch option**, a game gets the newest state before it starts, and a notification
  warns if another PC is playing it.
- **Started any other way**, the service warns instead: another PC is playing it, the server has a
  newer state that is not loaded here, or a conflict is open. Quit without saving, and the newer state
  is loaded.

The launch option also asks on the PC itself: a desktop notification offers *use the newest* or *keep
mine*. Without an answer within a minute the PC keeps its own state. The question stays open:

```bash
spielstand-agent games                    # shows it, as does explain
spielstand-agent conflict GAME mine       # or: theirs (loads once the game is closed)
```

Comparing the files and *Keep both* are in the web UI.

## Games with Steam Cloud

Games whose saves Steam Cloud syncs are backed up, so they get versions too, but are not loaded
automatically, to not fight with Steam. Loading by hand from the web UI works.
`restore_steam_cloud_games = true` in the agent's configuration changes that.

## Retention

Old versions are thinned out:

| Age | Kept |
|---|---|
| up to **7 days** | every version |
| up to **90 days** | one per day |
| older | one per week |

Never removed: versions you marked *Keep*, the current state, every PC's base, open branches, the
newest version of every PC, and the newer state an open alert offers to bring back.

- Removed versions stay in the server's trash for 30 days. The game's page lists them under its
  versions; *Bring back and keep* returns one and marks it *Keep*.
- One whose saves turn up on a PC again comes back out.
- After 30 days the files are gone. The server still knows its place in the history, a checksum of its
  saves and the play time, so its neighbours stay connected and its saves are still recognised as old.
- Once an hour the server also removes save packages that no version has named for 30 days (an upload
  that broke off) and temporary files untouched for a week.
