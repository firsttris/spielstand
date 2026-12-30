---
description: >-
  How Spielstand syncs saves: versions, the rules that keep them safe, conflicts, older saves over newer ones and retention.
---

# How syncing works

Syncing saves is easy until two PCs disagree. Spielstand is built around one rule: **no save is
ever lost**, whatever the order in which PCs go on and off, games run and networks fail.

## Versions

Every backup of a game is a **version**: a compressed package of the save files, identified by its
content, with the PC, the time, the reason (after a session, before a restore, …) and the version it
was based on (its *parent*). The saves in a version are never changed. A game's history is a tree
of versions; its **current state** (*head*) is the newest version every PC should have.

A PC backs up on its own. To be sure before something risky, *Back up now* next to a PC on the game's
page does it at once; without a change since the last backup there is no new version.

![The versions of a game, from every PC](screenshots/versions.png)

## Paths on every PC

A version names its files the same way on every PC: relative to the home folder or a store's
library (`<home>/…`, `<root:steam>/…`), so it loads on a PC with another user name or library
location. A home folder reached through a link counts as the home folder: Fedora Atomic
(Silverblue, Kinoite, Bazzite) keeps the homes in `/var/home` and links `/home` to it, so
`/home/tristan/.bs5` and `/var/home/tristan/.bs5` are both `<home>/.bs5`, and a version from the
Steam Deck loads there through the home folder the PC uses. Older agents stored such saves with the
home written out (`/var/home/tristan/…`); the server rewrites those file lists to `<home>/…` when it
starts, for the users whose home the PC named in its last report, without touching the packages.
Until then, conflicts compare such paths as `<home>/…`, so identical files are not listed as
different.

A file keeps its name. Once it is in a version, every PC that has the version goes on calling it so,
even where it would be named differently today:

- **Upper and lower case.** In a Wine prefix, as on Windows, `My Games` and `my games` are the same
  folder. Saves are loaded into the folder that is there, however it is spelled. If a prefix has both
  spellings, only you know which one the game uses: the game shows both places, and nothing is backed
  up or loaded for it until you moved one of them away. Only if one folder has everything that is in the
  other, with the same content, the fuller one counts. A version that has both spellings already is not
  loaded on a PC that has the folder once, as the game would read only a part of it; the message says
  what to do.
- **A game folder added later.** Saves below it keep the names they had, so older versions still
  load.
- **Linked folders.** Plain Wine links a profile's `Documents` to the one in your home. Saves
  found through the link are named by their place in the prefix, where a PC with Proton or Windows
  has them. Older agents named them after the home folder (`<home>/Documents/…`). Such a history keeps
  its names. A PC reads them as the documents of the game's prefix, unless the version has files in
  those as well, or the game has saves in the home's documents there: then they mean the home. If the
  agent does not know the game's prefix, it asks.
- **Two places.** A native game saves in the home's documents and its Windows version in a prefix. If
  a PC has both, both are backed up, each under its own name, and a version puts each back where it
  was. If the home's save goes and the game begins anew in the prefix, or the other way round, that
  does not follow on the save that went: the web UI asks which one counts. Files moved without a change
  are no question. A prefix you chose gets what is loaded; a save in the home that only another prefix
  links to is backed up as well, and goes to the trash when a version without it is loaded.
  After a load the agent looks where the game's saves are; if one is not where it was written,
  the load is undone.

A PC where a game is new takes the names from the server's current version. Only a save made there
without the server, before it ever had one of the versions, can look like another state although the
files are the same. Saves that are new to the server are looked up under the other names they may have
had as well, so an older save another program put back is recognised.

## The safety rules

1. **Back up before writing.** Before the agent writes saves to a disk, it stores what is on that
   disk as a version of its own (*saved before loading*). If the disk holds something no version has
   yet, it is uploaded first; offline it waits in the agent's outbox.
2. **Write atomically.** A version whose file list does not match its hash is refused. New files are
   written next to the old ones, with the time they were last played, checked against their hashes and
   only then renamed into place (one that is the same already is left alone), and only if the disk still holds what was just backed up; if it
   changed meanwhile, the agent looks again and decides anew. Files the version does not have go to
   the agent's trash (kept for 30 days), not away, and so does a file in a target's place that is in no version. If
   anything fails, the previous state is put back.

    A crash or a power cut in the middle is no exception. The agent notes what a load is about to
    change; whichever part of it comes first afterwards, the service or a game started through the
    launch option, puts the previous state back, also without the server. It goes only by what is
    in the files: if you played on since, that state stays, a notification says so, and it is
    backed up like any other. If the load had changed a part of the files and the others are on a
    drive that is not there now, the game waits for the drive: the half is no state of its own.
3. **Decide by ancestry, never by clocks.** Each PC remembers which version it last had (its *base*)
   and what its saves looked like then. That gives four cases:

    | On the PC | On the server | What happens |
    |---|---|---|
    | unchanged | unchanged | nothing |
    | unchanged | a newer version | the PC loads it (*fast-forward*) |
    | changed | unchanged | the PC uploads its state, it becomes the current one |
    | changed | a newer version | **conflict**: both are kept, you choose |

    A state that still waits for its upload counts as newer than what the server has: nothing is
    loaded over it until it has arrived, also when the server answers everything but the upload.

    So does a state the server never had although it had confirmed it: the server lost its data and was
    [rebuilt](recovery.md#rebuilding-a-lost-server) from a mirror or backup that ends earlier. The PC
    uploads it again, and if the server has another state, you choose. If several PCs have it, it stays
    on all of them until then. A state that is no longer on the disk either, because you played on from it
    offline or another program replaced it, comes from the PC's cache of packages (30 days): it becomes a
    version again, and never the current state or one to choose. One case cannot be told apart: if you had just started over and the new
    save is byte for byte an old one, the PC follows the current state; load the new game by hand.

4. **The server moves the current state only by compare-and-swap.** An upload says which version it
   is based on; the server makes it the current state only if that is still the current state. Two
   PCs uploading at the same moment cannot overwrite each other: the second becomes a *branch*.
   What counts is the saves, not the version's name: an upload that holds the current state's
   saves is kept without a conflict, and one whose parent holds them continues the current state.
   So two PCs that got the same saves another way (copied, or a home written differently before
   the server rewrote it) are not asked to choose.
   The same holds for the web UI: a choice or a load says which state the page showed, and the
   server refuses it if a PC uploaded meanwhile; the page then shows the new state.
5. **A running game is never touched.** The agent sees running games (also under Proton) and loads
   nothing while one runs; the web UI shows which PC is playing what. It looks right before it
   writes, not only when it starts to load.
6. **One at a time.** The service, the launch option and the command line are programs of their own.
   Only one of them works on a game at a time, and a game started through the launch option waits
   for a write that has begun, but never long: after 20 seconds it starts with the state on the PC.

## Modes: sync or back up only

Each game has a mode; new games get the default mode from the settings, *Game settings* on a game's page can change it.

- **Synchronize**: the four cases above. Every PC follows the current state.
- **Back up only**: every change on a PC is backed up as a version right away, but nothing is ever
  written to a disk on its own. Use it while another program still syncs the saves, or for a game
  you want versions of but play on one PC. Loading a version by hand from the web UI still works.

A game set to *Synchronize* is backed up only on a PC whose save lies in a folder that another
program keeps in step (see [Other sync programs](#other-sync-programs)), and on the PC that proposed
a [custom game](custom-games.md#from-a-pc-proposals) until it is taken over in the web UI; the web
UI says so on that PC's row.

*Game settings → Hide* takes a game you do not care about out of the lists. Nothing changes for its
saves: it keeps its mode, and a conflict or an overwritten save still shows up under *Needs you*.

## Loading a version

*Load this version* on a game's page sends the version to a connected PC. The PC first backs up what
it has, then writes the version.

The page keeps the version and the PC it shows, or that you chose, while PCs upload, connect and
disconnect, so a click never loads another version or on another PC. Nothing can be loaded on a PC
that is offline or plays the game right now: *Load this version* is then disabled and the page says
why. The server refuses it too, before anything changes, if the game was started a moment ago. The files the load replaces, adds or removes on that PC are listed, the ones that stay the same are folded
into one line. If it is not known what the PC has (a save it never synced), the page says so.

Loading means *continue from here*: the loaded version becomes the current state, so what you
play next builds on it. If a PC uploaded a new state after the page was shown, nothing is loaded
and the page says so: look at the new state first.

- What the PC had and could not upload yet arrives later as a version, and nothing more: the loaded
  one stays the current state, and there is no conflict about it. (A server older than the agent
  still treats it like any upload.)
- In *Synchronize* mode every other PC follows it, each backing up its own state first.
- In *Back up only* mode only the chosen PC changes.

## Older saves over newer ones

Another program (a sync tool, a copy by hand, a cloud restore) can put an older save over a newer
one. The agent notices when a PC's saves become a version the server already knows that is not
descended from what the PC last had (a state grown from the same saves counts as descended). It
then:

- records the change as a version, so nothing is lost,
- raises an alert on the game's page and a row in *Needs you* on the overview: *on PC X the state from … was replaced by an
  older one*,
- in *Synchronize* mode, does not upload the older state as the current one; the PC catches up with
  the current state again.

The server checks this too, for a PC that noticed the change while it had no connection: a known
older state that arrives later is stored and raises the alert, but does not become the current one.
It is recognised even if its version was [removed](#retention) in the meantime.

The saves of an imported version are the exception: they are not recognised as older ones. If another
program puts them back, they become the current state, and the newer one stays in the history.

Two ways back to an older state are meant, and work as before:

- **You load an old version.** It is the current state from then on.
- **You start over**, and the new game's first save is the same, byte for byte, as an old one. What
  a play session leaves behind always counts as progress. Only if the service notices the file
  while the game is still running does it look like an old save put back: then dismiss the alert,
  and choose the new game when the page asks which of the two states counts.

If you play on from an older save that another program put back while the PC was offline, the page
asks as well: both states are kept, neither replaces the other on its own.

The alert offers to load the newer state back onto that PC, or to dismiss it. If the current state
builds on the newer one, because another PC played on from it, that PC gets the current state instead.
Otherwise the newer state becomes the current one, as with any [version you load](#loading-a-version);
the page asks first if that takes the place of a state that does not build on it, or settles an open
conflict. The alert goes away on its
own once the PC holds the newer state again, or a state built on it.

![An older save over a newer one](screenshots/overwritten.png)

## Games in Wine prefixes

Under Linux most Windows games keep their saves inside their own Wine prefix
(`<prefix>/drive_c/users/<name>/…`). Spielstand stores those saves relative to the prefix and the
Windows profile, so the same version can be loaded into a different prefix on another PC: the
Steam Deck's prefix on the SD card and the desktop's in `~/Games` hold the same save. In a prefix,
the profile `steamuser` is used, otherwise the only profile there is. If the same save lies in
two profiles (one from plain Wine, one from Proton), the one in that profile is backed up and
loaded; the other one stays where it is.

A [Windows](windows.md) PC counts as the inside of one prefix, so it shares these saves too.

Which prefix belongs to a game on a PC is found in this order:

1. the prefix chosen for that PC on the game's page,
2. the one [Laufzeit](agent.md#where-it-looks-for-saves) game of that name,
3. the prefix the saves are in right now,
4. the prefix the version came from, if the same path exists here.

If several prefixes could fit, nothing is written; the game's page asks which one it is, and the
overview lists the game under *Needs you*. Once the
game's own prefix (1 or 2) holds saves, saves of the game in other prefixes, such as an old prefix
it moved out of, are left alone: they are neither backed up as the game's state nor overwritten.

![Where each PC keeps a game's save](screenshots/locations.png)

## What the overview says

*Needs you* lists what only you can settle: open [conflicts](#conflicts), an older save put over a
newer one, a game that loads nothing on a PC until you choose its prefix or emulator, start it once
in the emulator, or look at why loading failed, a failing offsite copy and agents to update.
The card shows how many there are. With an open conflict it starts unfolded, otherwise folded; click
it to fold the rows in or out, and the browser remembers that.
A PC that merely holds another state than the current one is not listed: it catches up on its own,
or is meant to differ (*Back up only*). Nor is a PC that does not have the game: no launcher, Laufzeit
or emulator there knows it and it never had saves of it, so a state from another PC has no place there.
The game's page says so, and still takes a prefix if the game is there after all. The overview then says how many games are not at the
current state on every PC instead of *Everything in sync*.

## When a place is missing or unclear

What the agent cannot see is not gone, and it does not guess. In these cases it backs up and loads
nothing for the game on that PC, and the game's page, the tray icon and `spielstand-agent explain` say
why:

- The prefix the game is assigned to (1 or 2 above) is not there, for example because its drive is
  not mounted. A save in another prefix does not stand in for it. If the prefix is gone for good,
  the game's page takes a new one.
- A save belongs into the game's folder in a Steam library, but the game is in none of the libraries
  here. If the PC never had saves of it either, the game counts as not on that PC, and nothing
  is asked. With several libraries the save goes where the game is, also when a folder of the
  game was left behind in another one, whose save stays where it is.
- The same save lies in two libraries with different contents, and Steam's records do not say
  which one the game is in.
- A folder of the game's saves cannot be read: the files in it do not count as deleted. The same
  goes for a folder on the way to them, such as one with a folder per account, and for any reason: no
  permission, a drive that fails, a network folder that is not reachable. This one, like any other
  backup that fails, is shown when it happens twice in a row.
- The name of a save is not valid UTF-8, so it could not be stored under it. The game is not backed up
  without it; the message names the file, and once you renamed it the backup goes on.
- The manifest no longer names any places for a game this PC keeps in step (see
  [Games the manifest renames or drops](ludusavi.md#games-the-manifest-renames-or-drops)).

The agent also remembers where a game's saves were. If that place is gone and it finds other saves
somewhere else (an old prefix after the new one was deleted, or only a part of the files while a
drive is missing), it backs them up, but as a state of their own: it is a
[conflict](#conflicts) for you to decide, never on its own the current state of every PC. If the
saves simply moved, nothing is asked.

## A new PC

A new PC follows every game it has installed (found by a launcher, Laufzeit or a prefix chosen in
the web UI), also when it has no saves for it yet: it loads the current state as soon as it knows
where the saves go.

## Other sync programs

Two programs that both sync the same save files fight each other. The agent checks every save
folder:

- **Syncthing**: if the save lies in a Syncthing folder and is not excluded in its `.stignore`, the
  game is backed up only on that PC, and the web UI shows the folder and why. Where a link leads
  is what counts, and with saves in several Syncthing folders each must leave them out. A new
  PC is checked before the first load: the state waits until the folder it goes to leaves it out.
- **[Stellwerk](https://github.com/firsttris/stellwerk)**: Spielstand writes the save folders of every
  game it synchronizes, also of one that is not loaded here yet for the reason above, to
  `~/.local/share/stellwerk-agent/ignore.d/spielstand.list`; Stellwerk then
  leaves them out, so it syncs the game and the prefix and Spielstand the saves.

## Conflicts

A conflict happens when a game was played on two PCs without a sync in between, for example on the
Steam Deck in the garden without Wi-Fi. Both states are stored. The web UI shows them side by side,
measured from the state both grew from (their *common ancestor*, found by following each version's
parent):

- when and why each was saved, and on which PC,
- how long was played on each side since the common ancestor, in how many versions,
- which files each side changed, added or removed since then, with their sizes, and which file
  both sides changed differently (only one of those changes can be kept).

A PC that plays on while a conflict is open stays one side of it: its newest state is the one to
choose, the ones before it stay in the list of versions.

A branch whose saves later become the current state (the other PC got them another way) has
nothing left to choose; its conflict closes by itself.

If no common ancestor is known (it was removed by [retention](#retention), the history was
imported, or one side is a PC's first state), the states are only compared with each other.

Choosing one makes it the current state. The other one stays a version you can load any time.
The overview lists every open conflict under *Needs you*, and the game's versions show it as a
fork: two lines that grow from their common ancestor. Until you chose, none of the states is called
the current one.

### Keep both

If each PC changed *other* files since the common ancestor (two people, each on their own save
slot or farm), the chooser also offers **Keep both**: a new version takes every file from the PC
that changed it, and becomes the current state; every PC then loads it, each backing up its own
state first. Both states so far stay versions. It is offered only when no file was changed on both
sides, both sides changed something and at least one file is left, and it happens only when you
click it, never on its own: some games keep one file over all their slots (an index), and a state
put together from two PCs may then not fit. If in doubt, choose one state.

The new version has two parents, the current state it replaces and the other PC's state. Every
decision by ancestry follows both, so a PC whose saves are later replaced by the kept-both state
(by another program, say) counts as having moved forward, not back.

![Choosing between two states of a game](screenshots/conflict.png)

Better still is no conflict. Started through the launch option, a game gets the newest state
before it starts, and a notification warns if another PC is playing it right now. Started any
other way, the service sees the game start and warns instead: another PC is playing it, the server
has a newer state that is not loaded here, or a conflict is open. Nothing is loaded into a running
game; quit without saving, and the newer state is loaded once it is closed.

On the PC itself, the launch option asks too: a desktop notification offers *use the newest* or
*keep mine*. Without an answer within a minute the PC keeps its own state, which is also safe.
The question stays open: `spielstand-agent games` and `explain` show it, and
`spielstand-agent conflict GAME mine` or `theirs` answers it later (loading waits until the game is
closed). Comparing the files and *keep both* are in the web UI.

## Games with Steam Cloud

Games whose saves Steam Cloud already syncs are backed up, so they get versions too, but are not
loaded automatically, to not fight with Steam. Loading such a version by hand from the web UI works.
`restore_steam_cloud_games = true` in the agent's configuration changes that.

## Retention

Old versions are thinned out, never the ones that matter:

- the last **7 days**: every version,
- up to **90 days**: one per day,
- older: one per week.

Never removed: versions you marked *keep*, the current state, every PC's base, open branches and the
newest version of every PC, and the newer state an open alert offers to bring back. Removed versions
stay in the server's trash for 30 days: the game's page lists them under its versions, and *bring back
and keep* returns one and marks it *keep*. If a PC turns out to hold the saves of one of them again, it
comes back out.

After that the files are gone, but the server still knows where the version stood in the history and
which saves it held (a checksum) and how long was played for it. So the versions before and after it
stay connected, and its saves are still recognised as old if they turn up again.

Once an hour the server also clears away what no version needs: save packages that no version has named
for 30 days (an upload that broke off, for example), and temporary files nobody touched for a week.
