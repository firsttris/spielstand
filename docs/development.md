---
description: >-
  Build Spielstand, run its checks and understand how server, agent and web UI fit together.
---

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
decky/        the Steam Deck plugin for gaming mode
install/      install.sh and install.ps1, served by the server with its own address filled in
docker/       the image: server, agent binaries, rclone
docs/         the documentation
website/      the website built from docs/
```

The types in `web/src/bindings` are generated:

```bash
cargo test -p spielstand-protocol --features ts
```

### The sync decision

- **The decision** (`core/src/decide.rs`): a pure function of the PC's base, the disk and the server's
  current state. Everything around it only collects these and carries out the result.
- **The plan** (`core/src/plan.rs`): the decision plus the game's mode gives what to do: adopt a known
  state, report an overwrite, upload, load. In *back up only* it never writes (property test).

### Uploads

`server/src/versions.rs` moves the current state with
`UPDATE games SET head = ?, updated_at = ? WHERE id = ? AND head IS ?`; anything else becomes a branch.

- The web UI's choices and loads send back what the page showed (`SeenState`: head and open branches)
  and move the head the same way (`continue_from`). "Keep mine" on a PC closes only that PC's conflicts.
- An upload begins with an `UploadManifest`: the version and `setAside`. The agent sets it for what
  waited in its outbox when a person loaded another version; the server stores it and moves nothing.
  An upload already on its way at that load is sent once more, saying so, and the agent puts the
  loaded version back.
- `server/src/upload_validation.rs` checks every upload, repeats too, against its manifest before
  publishing it. It streams file contents, caps decoder history at 64 MiB and runs at most two checks
  at once. Stored versions are not revalidated.
  - The upload itself is wrong: 4xx, the agent packs the saves again.
  - Server trouble (full disk): 5xx, the agent sends the same package later.

### Conflicts and history

- **Conflicts** (`core/src/ancestry.rs`, `core/src/compare.rs`, `server/src/conflicts.rs`): every side
  is measured from the common ancestor (`parent`, never time), file by file by SHA-256. Versions in
  the trash count; ancestors removed for good keep their place, but no files to compare with.
- **Keep both** (`server/src/keep_both.rs`, `compare::merge`): a new version by the device
  `spielstand`, with two parents (`parent` = the head, `merged_from` = the branch), which
  `known::ancestors` and `conflicts::parents` follow. Only the server makes these; an upload's
  `merged_from` is dropped.
- **History** (`server/src/known.rs`): which version holds given saves, and whether it grew from what
  a PC had. `gc.rs` leaves a row in `removed_versions` per version removed for good, so whatever
  follows parents reads both tables.

### Paths and names

A content hash holds the files' names, so a name must not depend on how the disk spells or links a
folder. A name in a history is never changed.

| Files | Job |
|---|---|
| `core/src/portable.rs`, `agent/src/prefixes.rs` | Wine prefixes: stored as `<prefix>/drive_c/users/<user>/…`, resolved into this PC's prefix when written |
| `agent/src/anchored.rs`, `server/src/home_paths.rs` | a home behind a link (Fedora Atomic's `/home` → `/var/home`) is `<home>/…` too; the server rewrites old file lists at every start |
| `file_names.rs`, `disk.rs` | keep the names of the version on the disk (`file_names` in the agent's database); names for new files |
| `targets.rs`, `spelling.rs` | where a name goes, and in which spelling |
| `home_documents.rs`, `origin.rs` | whether an older agent's `<home>/Documents/…` means the home or the prefix |
| `each_once.rs`, `spelled_twice.rs` | two files never share a name; a folder in two spellings |
| `other_names.rs` | what else a file may be called, for asking the server and for bases without noted names |

### The agent

`agent/src/agent.rs` holds what a PC knows: settings from the server, where saves are, which games are
installed (`games_to_follow`).

| File | Job |
|---|---|
| `sync.rs` | the flows |
| `watch.rs` | the save-folder watcher |
| `report.rs` | what goes to the web UI |
| `foreign.rs`, `held_back.rs` | Syncthing and Stellwerk; the check for other sync programs before a first load |
| `status.rs` | what the person at the PC sees: connected, work, conflicts, problems, outbox |
| `tray/` | the status as a StatusNotifierItem with a dbusmenu on zbus: `view.rs` (pure), `icon.rs`, `watcher.rs` |
| `conflicts.rs` | announces a conflict once |
| `outbox.rs`, `client/transfer.rs` | send what waits; a transfer gives up when nothing moves, not after a total time |
| `kept.rs` | sends a state again that a rebuilt server no longer has |
| `expiry.rs` | removes old packages and trash |
| `connection.rs` | the live connection |

- Watcher, server pushes, scan, end of a session and catch-up are separate tasks. Each flow holds its
  game's lock (`lock_game`, also a `flock` for the launch wrapper and command line, `locks.rs`).
- A flow over many games runs in a `Pass` (`pass.rs`) that shares one `heads` request and one listing
  of the Wine prefixes. Before a head is loaded or a conflict asked about, the server is asked again.

### Writing to disk

- **The gate** (`agent/src/gate.rs`): every write passes it. `restore.rs` holds the game's lock, backs
  up the disk, stages the version and swaps it in only while the game is not running (`running.rs`)
  and the disk still holds what was backed up. A `Refusal` is not a problem of the game.
- **Writing saves** (`agent/src/write.rs`) stages, verifies, renames and rolls back; `disk.rs` reads.
  `swap.rs` plans the changes, `journal.rs` writes them down first, `settle.rs` judges a load that a
  crash cut off, `stop.rs` lets SIGTERM and the agent's own update wait for a write.
- **Unclear places** (`agent/src/unclear.rs`): what keeps a game from being backed up is an `Unclear`
  error with a `GameProblem` (`disk.rs`, `place.rs`, `core/src/steam.rs`), so no flow goes on.
  `origin.rs` notes the folders a base was found in: saves in another folder have no parent.
  `Scanner::save_files` returns an error for a folder it cannot read. A server older than a problem
  gets it as a failed load, or it would refuse the whole report.
- **Packing** (`core/src/pack/capture.rs`) hashes exactly the bytes passed to tar and rejects the
  capture when a file changes under it. See the
  [limits of backups while a game runs](agent.md#what-it-does-on-its-own).

### Server and web UI

- **Pairing** (`routes/agent.rs`, `web/src/components/pair-dialog.tsx`): the server notes which device
  used a code, so the dialog also sees a PC that pairs again.
- **Leftovers** (`server/src/leftovers.rs`): an upload cut off leaves a package no version names. The
  hourly sweep lists it in `unused_packages` and removes it after 30 days there. Code that stores a
  package calls `leftovers::claim` first and stores the version with `versions::insert`.
- **What the game page loads** (`server/src/queries.rs`, `web/src/components/game/loaded-files.tsx`):
  versions come with their number of files only; the lists come from `/api/versions/{id}/files`.
  `server/src/app.rs` compresses text answers, not packages, the agent's binary or pictures.
- **Live pages** (`server/src/routes/changes.rs`, `web/src/lib/live.ts`): over server-sent events the
  server says *something changed* (seen by SQLite's `data_version`, so writing code need not tell
  anyone), and the page asks the API again; without that line, every five seconds. A query whose
  answer changes on its own takes `...live()`.
- **Errors** (`protocol/src/errors.rs`, `server/src/error.rs`, `web/src/lib/errors.ts`): a refusal is a
  text for logs and command line plus a stable code; the web UI words it by the code, in the person's
  language. A new code needs a text there, or the type check fails.
  - An answer without a code came from something else, such as a proxy in front of a restarting server.
  - When loading fails, a page keeps what it shows and `components/server-trouble.tsx` says it may be
    old. An ended session leads to the login (`lib/query-client.ts`).
- **The look:** colours, radii and fonts come from the cyan palette (`cyan.css`) of
  [`@firsttris/design`](https://github.com/firsttris/design), shared with Stellwerk and, with an amber
  accent, with Haul and Namarr.
  - `web/src/styles.css` maps its tokens to shadcn/ui's names; the package checks their contrast.
  - `components/app-shell.tsx`: the sidebar (a bar on small screens, on a phone with its foot below
    the content) with language and theme (`components/app-switches.tsx`, `lib/theme.ts`) and the
    status box, built like Haul's and Namarr's. The login card has the same head.

### Cover art

`server/src/covers/`; the web UI loads covers and thumbnails only from this server
(`routes/covers.rs`, `web/src/components/ui/game-cover.tsx`,
`web/src/components/game/cover-picker.tsx`). The demo answers for Steam and SteamGridDB itself
(`examples/demo/steamgriddb.rs`).

- `steam_ids.rs` reads Steam ids from the Ludusavi manifest, `fetch.rs` asks Steam where a cover is,
  `store.rs` keeps it on disk.
- `catalog.rs` decides what is due and which cover a game shows (by hand, then Steam, then
  SteamGridDB); `worker.rs` fetches slowly in the background.
- SteamGridDB: `sgdb.rs` (its API), `key.rs` (the person's key), `matching.rs` (is a name a sure
  match), `sgdb_worker.rs` (automatic fetch), `choose.rs` (the picker; `runtime.rs` remembers the
  grids it listed, so the browser names only ids).

### Agent extras

- **Switch emulators** (`agent/src/emulators/`): `yuzu.rs` and `ryujinx.rs` read each family's layout
  (profiles, save folders, names), `mod.rs` finds the installs and picks a title's save folder,
  `scanner.rs` adds them to Ludusavi's scanner. Saves are stored as `<switch>/…`.
- **Custom games** (`core/src/custom.rs` checks the paths, `server/src/custom_games.rs` stores them):
  - A device's proposal goes only into that device's `AgentSettings` and is backed up only there until
    the web UI takes it over. A device proposes only names nobody knows yet (`custom_games::is_new`),
    so its versions reach no other device.
  - Taking over sends back the `changedAt` the page showed, so a proposal changed since is refused.
  - `disk.rs` and `write.rs` never read or write a file in the folders for keys and passwords or start
    programs (`custom::is_protected_file`), whatever path or version names it.
  - The agent adds them to Ludusavi's manifest (`Scanner::set_custom_games`).
- **The command line** for people and assistants: `agent/src/inspect.rs` (what `games` and `explain`
  show), `custom.rs` (try out, propose), `choices.rs` (prefix, back up only), `text/` (answers in
  German and English side by side; `lang.rs` picks by the session's locale). `main.rs` and
  `commands.rs` are the binary. `agent/skill/SKILL.md` is the skill for Claude Code that
  `skill install` writes.
- **Gaming mode** (`decky/`): a [Decky Loader](https://decky.xyz) plugin after its
  [template](https://github.com/SteamDeckHomebrew/decky-plugin-template). `main.py` runs the agent's
  command line (`status --json`, `sync`, `conflict`) and holds no rules of its own. `overview.rs` is
  what `status` says, from the store and the server only, so it is quick. `pack.sh` builds the ZIP the
  release carries.
- **Ludusavi** is used as a library, pinned to one version (`ludusavi = "=0.32.1"`), behind the
  `Scanner` trait in `agent/src/engine.rs`, tested against the real crate.
  - `engine/manifest.rs` says when its manifest is downloaded, `engine/names.rs` which name a renamed
    game goes by (`names.rs` tells it the names in use).
  - `lookup.rs` finds a game's files; `lookup/on_the_way.rs` says what it cannot see (an unreadable
    folder, a name that is not Unicode), which is an error and never "no saves".

## Tests

| Command | Covers |
|---|---|
| `cargo test -p spielstand-core` | decision table, packing, paths, retention (with property tests) |
| `cargo test -p spielstand-server` | API against a real server: CAS, parallel uploads, auth, mirror, import |
| `cargo test -p spielstand-agent` | sync scenarios with two PCs, the real Ludusavi scanner, the command line as a binary, the tray icon on a private session bus (needs `dbus-daemon`) |
| `cargo test -p spielstand-agent --test simulation` | random histories, see [Simulation](#simulation) |
| `cargo test -p spielstand-agent --test windows` | the Windows agent as a binary (on Windows, or under Wine); CI runs it on Windows, with the other agent tests that are not about Linux (but for the random histories, which run there at night) and `install/test.ps1` |
| `cd web && bun run test` | unit tests (Vitest) |
| `cd web && bun run e2e` | Playwright against the demo server, its runner on Bun (`bun --bun playwright test`); axe checks every page for accessibility |
| `cd web && bun run e2e:stack` | Playwright against the whole chain: a server and two real agent processes with their own homes and Wine prefixes (`cargo build -p spielstand-agent` first) |
| `cd decky && bun install && bun run test` | the gaming-mode plugin: its page with stand-ins for Steam's components, its backend with one for the agent |
| `install/test.sh target/debug` | the one-line install against a fresh server (as a normal user) |

### Simulation

It checks the central promise: whatever happens, every state a game's saves were ever in on any PC is
still a version.

The histories have PCs, outages, restores and choices in the web UI, also with a save folder each PC
spells differently. `SPIELSTAND_SIM_CASES` sets how many: CI runs 64, a nightly job 3000, which opens
an issue with a link to the run if it fails.

- Each PC has two agents, the service and the launch wrapper, with only the files and the database in
  common.
- Uploads, and the question whether the server knows a state, can fail while it answers everything
  else.
- A step that changes a disk must leave it with the server's current state; none may change it while
  the game runs.
- A load can be cut off at any slot: the mixture it leaves must never become a version.
- It clicks the web UI's conflict chooser, sometimes on an outdated view: a choice or "keep both" goes
  through exactly when nothing changed since, and "keep both" holds each file as the side that changed
  it.
- Versions are loaded by hand in between: what the PC had not sent by then is never the current state
  or a choice again.
- Retention removes versions and older saves come back: only retention may take a state away, never
  one in use, and an older save becomes current only through a play session or a person's choice.

## Checks

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd web && bun run lint && bun run typecheck && bun run test && bun run build && bun run e2e && bun run e2e:stack
cd website && bun install --frozen-lockfile && bun run build && bun run typecheck && bun run check:dist   # the documentation
```

`bun run lint` is Biome (warnings fail) followed by the checks of
[firsttris/workflows](https://github.com/firsttris/workflows#checks), configured in `checks.json`:

| Check | Rule |
|---|---|
| `checks file-size` | no file of `web/src` or of a crate's `src` and `examples` past 400 lines |
| `checks pages` | `web/e2e/accessibility.spec.ts` (axe) opens every page of the router |
| `checks i18n` | both message files hold the same messages, each one is used, no text is written in the code (`// i18n-ignore` for one that only looks like text) |
| `checks cycles` | no ring of imports between `components`, `components/game`, `components/ui`, `lib` and `routes` |
| `checks let` | no `let` in `web/src` outside tests (`// let: <reason>` above one a loop needs) |

- What was over a limit before the checks is listed in `.checks/` and may only shrink.
- A function past 80 lines shows as a note in Biome and fails clippy (`too_many_lines`,
  `clippy.toml`); the older ones carry an `#[expect]` with the reason.
- On a pull request CI also prints hints that never fail it (`bun run checks:pr`): a function or
  component that grew past its limit, code without docs, a fix without a test.

## The whole chain by hand

```bash
cargo build -p spielstand-agent
cargo run -p spielstand-server --example stack
```

This starts a server on `:8469` (password `spielstand-stack`) and two PCs, *Desktop* and *Steam Deck*,
each a real agent process with its own home folder, Laufzeit library and Hades prefix.

- `GET http://127.0.0.1:8470/pcs` shows each PC's save file.
- `POST /pcs/{name}/stop` and `/start` switch a PC off and on.
- Edit a save file and watch it arrive on the other PC.

## Screenshots

`bun run screenshots` (in `web/`) takes the pictures in `docs/screenshots` from the demo server. On
GitHub: **Actions → Update screenshots → Run workflow**.

## Releases

**Actions → Bump version** raises the version in `Cargo.toml` and `web/package.json`, tags it and
starts the release:

- the agent for Linux (`x86_64`, `aarch64`) and Windows,
- the Decky plugin's ZIP,
- the image for Docker Hub (`tristanteu/spielstand`) and GHCR,
- the GitHub release with the agent binaries and the ZIP.
