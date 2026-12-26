# Development

Requires Rust (stable) and [Bun](https://bun.com) 1.5 (the version in `packageManager` of web/package.json).

```bash
git clone https://github.com/firsttris/spielstand && cd spielstand
cd web && bun install && bun run build && cd ..
cargo run -p spielstand-server --example demo   # server with demo data on :8467, password spielstand-demo
cd web && bun run dev                           # UI with hot reload on :5173, proxied to :8467
```

## Architecture

```text
crates/
  protocol/   types shared by server, agent and web UI (TypeScript through ts-rs)
  core/       pure logic: the sync decision, packing, portable paths, retention
  server/     axum + SQLite: API, web UI (embedded), mirror, Ludusavi import, retention
  agent/      the PC side: Ludusavi scanner, disk writes, sync, daemon, launch wrapper
web/          React 19 API on TanStack Redact, TanStack Router and Query, Tailwind 4, shadcn/ui-style components, Paraglide
install/      install.sh and install.ps1, served by the server with its own address filled in; the
              release key and sign.sh
docker/       the image: server, agent binaries, rclone
```

- **Conflicts** (`core/src/ancestry.rs`, `core/src/compare.rs`, `server/src/conflicts.rs`): the
  chooser's view, every side measured from the common ancestor (`parent`, never time) and compared
  file by file by SHA-256; versions in the trash still count, and so does
  the place of ones removed for good, but such an ancestor has no files to compare with.
  "Keep both" (`server/src/keep_both.rs`, `compare::merge`) packs a new version from both
  packages; it has two parents (`parent` = the head, `merged_from` = the branch), which
  `known::ancestors` and `conflicts::parents` follow. An upload's `merged_from` is dropped: only the
  server makes such versions, as the device `spielstand`.
- **History** (`server/src/known.rs`): which version holds given saves, and whether it grew from what
  a PC had. `gc.rs` leaves a row in `removed_versions` for every version it removes for good (id,
  parents, content hash, play time), so everything that follows parents reads both tables.
- **The decision** (`core/src/decide.rs`) is a pure function of the PC's base, the disk and the
  server's current state; everything around it only collects these and carries out the result.
- **The plan** (`core/src/plan.rs`) turns the decision and the game's mode into what to do: adopt a
  known state, report an overwrite, upload, load. In *back up only* it never writes; a property
  test holds it to that.
- **Wine prefixes** (`core/src/portable.rs`, `agent/src/prefixes.rs`): saves in a prefix are stored
  as `<prefix>/drive_c/users/<user>/…` and resolved into this PC's prefix when written.
- **Home paths** (`agent/src/anchored.rs`, `server/src/home_paths.rs`): a save the anchors don't
  name as found is compared again by real paths, so a home reached through a link (Fedora Atomic's
  `/home` → `/var/home`) is `<home>/…` too. At every start the server rewrites file lists that still
  have a reported home written out (content hash recomputed, packages untouched; `pack::unpack`
  finds the old entry names). With a known content hash equal to the disk's, the plan keeps the
  base instead of seeing a change.
- **The agent** (`agent/src/agent.rs`) holds what a PC knows: settings from the server, where saves
  are, which games are installed here (`games_to_follow`). `sync.rs` has the flows, `watch.rs` the
  save-folder watcher, `report.rs` what goes to the web UI, `foreign.rs` Syncthing and Stellwerk.
  `status.rs` is what the person at the PC sees (connected, work, conflicts, problems, outbox),
  written by the flows; `tray/` shows it as a StatusNotifierItem with a dbusmenu on zbus (`view.rs`
  is the pure part, `icon.rs` draws the pixmaps, `watcher.rs` registers with the panel whenever it
  appears).
  `outbox.rs` sends what waits: a flow only its own game's versions (it holds that game's lock), the
  service all of them, and a failure ends the turn of its game, not of the others.
  `kept.rs` notes what each package in the cache holds, and puts one back into the outbox, set aside, when
  the server never had it although a version was played on it here (a rebuilt server).
  `client/transfer.rs` moves packages and gives up when nothing moves, not after a total time.
  `expiry.rs` removes old packages and trash, `held_back.rs` checks a first load for other sync
  programs, `conflicts.rs` announces a conflict once. `connection.rs` is the live connection: it
  hands messages to a task of their own, so that work neither delays a ping nor ends with it.
  The watcher, the server's pushes, the scan, the end of a session and the catch-up run as separate tasks; each flow holds its
  game's lock (`lock_game`), so none decides on what another one has only half done. The launch
  wrapper and the command line are processes of their own, so that lock is also a `flock` on a file
  (`locks.rs`), which the kernel lets go of however a process ends. A flow over
  many games runs in a `Pass` (`pass.rs`): one `heads` request and one listing of the Wine
  prefixes for all of them, fetched again once the agent changed a base or its outbox, and always
  before a head is loaded or a conflict is asked about: another process may have uploaded.
- **The gate** (`agent/src/gate.rs`): every write passes it, whoever asks. `restore.rs` holds the
  game's lock, backs up the disk and stages the version; then it takes the write turn, looks once
  more whether the game runs (`running.rs`: the wrapper's marker, the processes, an emulator) and
  whether the disk still holds what was backed up, and swaps the files in. A wrapper marks its game
  as running first and then waits for the write turn once, so no write is under way when the game
  starts and none begins after. What does not go through is a `Refusal`, not a problem of the game.
- **Switch emulators** (`agent/src/emulators/`): `yuzu.rs` and `ryujinx.rs` read each family's
  layout (profiles, save folders, names), `mod.rs` finds the installs and picks a title's save
  folder, `scanner.rs` adds them to Ludusavi's scanner. Saves are stored as `<switch>/…`.
- **Unclear places** (`agent/src/unclear.rs`): what keeps a game from being backed up is an `Unclear`
  error with a `GameProblem` in it (`disk.rs` for the saves found, `place.rs` for where a version goes,
  `core/src/steam.rs` for the library a game is in), so no flow goes on with it. `origin.rs` keeps
  with a game's base the folders it was found in; other saves in another folder lose the
  base and so have no parent. `Scanner::save_files` returns an error for a folder it cannot read.
  A server from before a problem existed refuses the whole report, so it gets such a problem as a
  failed load.
- **Uploads** (`server/src/versions.rs`) move the current state with
  `UPDATE games SET head = ? WHERE id = ? AND head IS ?`; anything else becomes a branch. The web
  UI's choices and loads send back what the page showed (`SeenState`: head and open branches) and
  move the head the same way (`continue_from`); "keep mine" on a PC closes only that PC's conflicts.
  An upload begins with an `UploadManifest`: the version and `setAside`, with which the agent marks what
  waited in its outbox when a person loaded another version; such an upload is stored and moves
  nothing. One that was on its way already when the load set it aside is sent once more, saying so, and
  the agent then puts the loaded version back in its place.
  Before publication, `server/src/upload_validation.rs` checks every upload, including repeats,
  against its manifest. Only an upload that is wrong itself is a 4xx, after which the agent packs the
  saves again; trouble of the server (a full disk) is a 5xx, and the agent sends the same package later. Validation streams file contents, caps decoder history at 64 MiB and
  runs at most two checks at once. Stored versions are not revalidated.
- **Pairing** (`routes/agent.rs`, `web/src/components/pair-dialog.tsx`): the server notes which device used
  a code, and the dialog asks about the code it shows, so it also sees a PC that pairs again.
- **Leftovers** (`server/src/leftovers.rs`): a package is stored before its version, so an upload cut
  off in between leaves one no version names. The hourly sweep notes such packages in
  `unused_packages` and removes one only after 30 days on that list, so a database that is an older
  copy does not cost packages at once. Code that stores a package calls `leftovers::claim` first
  (the 30 days start again) and stores the version with `versions::insert`, which refuses it when
  the package is gone. Both the check and the removal hold SQLite's write lock.
- **What the game page loads** (`server/src/queries.rs`, `web/src/components/game/loaded-files.tsx`):
  the page asks for the game after every change, so its versions come with the number of their files
  only. The file lists are fetched from `/api/versions/{id}/files`, once each, for the version shown
  and the one it is compared with. `server/src/app.rs` compresses text answers (JSON, scripts,
  styles) for a client that asks for it; packages, the agent's binary and pictures go out as they
  are.
- **Live pages** (`server/src/routes/changes.rs`, `web/src/lib/live.ts`): an open page holds a line
  (server-sent events) on which the server says *something changed*, and asks the API again. The
  server sees it by SQLite's `data_version`, who is connected and the mirror's status, so new code
  that writes to the database need not tell anyone. Without the line (a proxy that holds it back) the
  page asks every five seconds. A query whose answer changes on its own takes `...live()`.
- **Errors** (`protocol/src/errors.rs`, `server/src/error.rs`, `web/src/lib/errors.ts`): a refusal is
  a text for logs and the command line plus a stable code; the web UI chooses its words by the code,
  in the person's language. A new code needs a text there, or the type check fails. An answer without
  a code came from something else, such as a proxy in front of a server that restarts. When loading
  fails, a page keeps what it shows and `components/server-trouble.tsx` says that it may be old; an
  ended session leads to the login (`lib/query-client.ts`).
- **Packing** (`core/src/pack/capture.rs`) hashes and counts the exact bytes passed to tar.
  Source identity, size and kernel change markers are checked before and after capture,
  including files read earlier in the same archive. A detected change rejects the capture and
  removes its temporary output. Failed captures do not advance the agent's base or enter its
  upload queue. See the [limits of backups while a game runs](agent.md#what-it-does-on-its-own).
- **Names and places.** A content hash holds the files' names, so a name must not depend on how the
  disk spells or links a folder. The agent keeps the names of the version the disk holds (`file_names` in
  its database) and calls the files by them (`file_names.rs`); `targets.rs` finds where a name goes,
  `spelling.rs` in which spelling. A name for a new file comes from its folders, or from `disk.rs`.
  A name in a history is never changed. Whether one from an older agent (`<home>/Documents/…`) means the
  home or the prefix is decided once for all names of a version (`home_documents.rs`); `origin.rs` notes which it was, and
  if that changes with the content, the disk has a state of its own. `each_once.rs`
  sees to it that two files never share a name; `other_names.rs` lists what else the files on a disk
  may be called, for asking the server and for a base whose names were not noted. `spelled_twice.rs`
  decides about a folder in two spellings.
- **Writing saves** (`agent/src/write.rs`) stages, verifies, renames and rolls back; `disk.rs` reads
  them. The changes are a list (`swap.rs`: each file's content before and after, and its place in
  the trash) that is written to disk (`journal.rs`) before the first one is carried out and removed
  once the base is set. A record found by `lock_game` is from a process that died: `settle.rs`
  compares the files with it. All as after: the load counts. Each one of the two: undone. Anything
  else was played since, and stays. With a folder away, a half that is changed stops the flow until
  the folder is back. `stop.rs` lets SIGTERM and the agent's own update wait for a
  write.
- **Cover art** (`server/src/covers/`): `steam_ids.rs` reads the Steam ids out of the Ludusavi
  manifest, `fetch.rs` asks Steam where a cover is, `store.rs` keeps it on disk, `catalog.rs` decides
  what is due and which cover a game shows (by hand, then Steam, then SteamGridDB), `worker.rs`
  fetches slowly in the background. SteamGridDB: `sgdb.rs` is its API, `key.rs` the person's key,
  `matching.rs` decides whether a name is a sure match, `sgdb_worker.rs` the automatic fetch,
  `choose.rs` the picker (`runtime.rs` remembers the grids it listed, so the browser names only
  ids). The web UI loads covers and thumbnails only from this server (`routes/covers.rs`,
  `web/src/components/ui/game-cover.tsx`, `web/src/components/game/cover-picker.tsx`). The demo
  answers for Steam and SteamGridDB itself (`examples/demo/steamgriddb.rs`).
- **Custom games** (`core/src/custom.rs` checks the paths, `server/src/custom_games.rs` stores them):
  a device's proposal goes only into that device's `AgentSettings` and is backed up only there until
  the web UI takes it over; a device proposes only names nobody knows yet (`custom_games::is_new`),
  so its versions reach no other device. Taking over sends back the `changedAt` the page showed, so a proposal
  changed since is refused. `disk.rs` and `write.rs` never read or write a file in the folders for
  keys and passwords or start programs (`custom::is_protected_file`), whatever path or version names it. The agent adds them to Ludusavi's manifest (`Scanner::set_custom_games`).
- **The command line** for people and assistants: `agent/src/inspect.rs` (what `games` and
  `explain` show), `custom.rs` (try out, propose), `choices.rs` (prefix, back up only), `text/` (the
  answers in words, German and English side by side; `lang.rs` picks by the session's locale); `main.rs` and `commands.rs` are the binary. `agent/skill/SKILL.md` is the skill
  for Claude Code that `skill install` writes.
- **Gaming mode** (`decky/`): a [Decky Loader](https://decky.xyz) plugin after its
  [template](https://github.com/SteamDeckHomebrew/decky-plugin-template). `main.py` runs the agent's
  command line (`status --json`, `sync`, `conflict`) and holds no rules of its own; `overview.rs` is
  what `status` says, from the store and the server only, so it is quick. `pack.sh` builds the ZIP
  the release carries.
- **The look** of the web UI: colours, radii and fonts come from
  [`@firsttris/design`](https://github.com/firsttris/design), its cyan palette (`cyan.css`), shared with
  Stellwerk and, with an amber accent, with Haul and Namarr. `web/src/styles.css` maps the package's
  tokens to shadcn/ui's names; the package checks their contrast. `components/app-shell.tsx` is the
  sidebar (a bar on small screens, on a phone with its foot below the content) with language and theme
  (`components/app-switches.tsx`, `lib/theme.ts`) and the status box, built like Haul's and Namarr's; the login card has the same head.
- **Ludusavi** is used as a library, pinned to one version (`ludusavi = "=0.31.0"`), behind the
  `Scanner` trait in `agent/src/engine.rs` with tests against the real crate; `engine/manifest.rs`
  says when its manifest is downloaded, `engine/names.rs` which name a renamed game goes by (`names.rs`
  tells it the names in use). `lookup.rs` finds a game's files; `lookup/on_the_way.rs` says
  what it cannot see (an unreadable folder, a name that is not Unicode), which is an error and never
  "no saves".

The types in `web/src/bindings` are generated:

```bash
cargo test -p spielstand-protocol --features ts
```

## Tests

| | |
|---|---|
| `cargo test -p spielstand-core` | decision table, packing, paths, retention (with property tests) |
| `cargo test -p spielstand-server` | API against a real server: CAS, parallel uploads, auth, mirror, import |
| `cargo test -p spielstand-agent` | sync scenarios with two PCs, the real Ludusavi scanner, the command line as a binary, the tray icon on a private session bus (needs `dbus-daemon`) |
| `cargo test -p spielstand-agent --test simulation` | random histories of PCs, outages, restores and choices in the web UI, also with a save folder each PC spells differently; `SPIELSTAND_SIM_CASES` sets how many |
| `cargo test -p spielstand-agent --test windows` | the Windows agent as a binary (on Windows, or under Wine); CI runs it, the other agent tests that are not about Linux and `install/test.ps1` on Windows |
| `cd web && bun run test` | unit tests (Vitest) |
| `cd web && bun run e2e` | Playwright against the demo server, its runner on Bun (`bun --bun playwright test`); axe checks every page for accessibility |
| `cd web && bun run e2e:stack` | Playwright against the whole chain: a server and two real agent processes with their own homes and Wine prefixes (`cargo build -p spielstand-agent` first) |
| `cd decky && bun install && bun run test` | the plugin for the Steam Deck's gaming mode: its page with stand-ins for Steam's components, its backend with one for the agent |
| `install/test.sh target/debug` | the one-line install against a fresh server (as a normal user) |

The simulation checks the central promise: whatever happens, every state a game's saves were ever in
on any PC is still a version. Each PC has two agents there, the service and the launch wrapper, with
only the files and the database in common; uploads, and the question whether the server knows a
state, can fail while it answers everything else; a step that changes a disk must leave it with the
server's current state, and none may change it while the game runs. A load can be cut off at any
slot: the mixture it leaves must never become a version. It also clicks the web UI's conflict
chooser, sometimes on a view that is out of date: a choice or "keep both" must go through exactly
when nothing changed since, and "keep both" must hold each file as the side that changed it.
Versions are loaded by hand in between: what the PC had not sent by then must never be the current
state or a choice again. Meanwhile retention removes versions and older saves come back: only
retention may take a state away, never one in use, and an older save becomes the current state only
through a play session or a person's choice. CI runs 64 histories, a nightly job 3000;
if that fails, it opens an issue with a link to the run.

## Checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd web && bun run lint && bun run typecheck && bun run test && bun run build && bun run e2e && bun run e2e:stack
zensical build --strict   # pip install -r requirements-docs.txt
```

`bun run lint` is Biome (warnings fail) followed by the checks of
[firsttris/workflows](https://github.com/firsttris/workflows#checks), configured in `checks.json`:

| | |
|---|---|
| `checks file-size` | no file of `web/src` or of a crate's `src` and `examples` past 400 lines |
| `checks pages` | `web/e2e/accessibility.spec.ts` (axe) opens every page of the router |
| `checks i18n` | both message files hold the same messages, each one is used, no text is written in the code (`// i18n-ignore` for one that only looks like text) |
| `checks cycles` | no ring of imports between `components`, `components/game`, `components/ui`, `lib` and `routes` |
| `checks let` | no `let` in `web/src` outside tests (`// let: <reason>` above one a loop needs) |

What was over a limit before the checks is listed in `.checks/` and may only shrink. A function
past 80 lines shows as a note in Biome and fails clippy (`too_many_lines`, `clippy.toml`); the ones
from before carry an `#[expect]` with the reason. On a pull request CI also prints hints that never
fail it (`bun run checks:pr`): a function or component that grew past its limit, code without docs,
a fix without a test.

## The whole chain by hand

```bash
cargo build -p spielstand-agent
cargo run -p spielstand-server --example stack
```

starts a server on `:8469` (password `spielstand-stack`) and two PCs, *Desktop* and *Steam Deck*,
each a real agent process with its own home folder, Laufzeit library and Hades prefix. `GET
http://127.0.0.1:8470/pcs` shows each PC's save file; `POST /pcs/{name}/stop` and `/start` switch a
PC off and on. Edit a save file and watch it arrive on the other PC.

## Screenshots

`bun run screenshots` (in `web/`) takes the pictures in `docs/screenshots` from the demo server. On
GitHub: **Actions → Update screenshots → Run workflow**.

## Releases

**Actions → Bump version** raises the version in `Cargo.toml` and `web/package.json`, tags it and
starts the release: the agent for Linux (`x86_64`, `aarch64`) and Windows, the image for Docker Hub
(`tristanteu/spielstand`) and GHCR, and the GitHub release with the agent binaries.

### The release key

The release signs the agents with an Ed25519 key, and every agent checks its updates with the public
half, which is in `install/release-key.pub` and becomes part of the agent. The job that signs
(`install/sign.sh`) builds nothing and stops the release when the key is missing or does not match.

To make the key, on your own PC (OpenSSL 3):

```bash
openssl genpkey -algorithm ed25519 -out spielstand-release.pem
```

Print the public half and put it as a line of its own into `install/release-key.pub`:

```bash
openssl pkey -in spielstand-release.pem -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n'; echo
```

Store the private half, the whole content of `spielstand-release.pem`, as the secret
`AGENT_SIGNING_KEY` of the environment `release` (*Settings → Environments → release → Environment
secrets*). Keep a copy where you keep passwords, and nowhere in the repository.

- **A new key**: add its public half as a second line and release once with the old key; the next release
  can use the new one.
- **The key is lost**: no agent takes an update from the web UI any more. Every PC needs the install
  command again, which does not check it.
- **The key leaked**: replace it as above at once, and take the old line out with the release after.
