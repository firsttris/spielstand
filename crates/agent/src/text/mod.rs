//! The command line's answers for people, in their language (`lang`); `--json` prints the data
//! instead.

mod custom;
mod overview;

use spielstand_protocol::{GameProblem, SaveMode};

use crate::{
    gate,
    inspect::{Explained, FoundFile, GameView, Games, OpenConflict},
    lang::pick,
    say,
    sync::{Outcome, head_device},
};
pub use custom::{choice_refusal, custom_games, preview, refusal, refused};
pub use overview::overview;

fn mode(mode: SaveMode) -> &'static str {
    match mode {
        SaveMode::Sync => pick("synchronisieren", "synchronize"),
        SaveMode::Backup => pick("nur sichern", "back up only"),
    }
}

pub fn bytes(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.1} GB", n as f64 / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64),
        n if n >= 1 << 10 => format!("{:.1} KB", n as f64 / 1024.0),
        n => format!("{n} B"),
    }
}

pub fn problem(problem: &GameProblem) -> String {
    match problem {
        GameProblem::NoPrefix => pick(
            "kein Wine-Prefix für das Spiel gefunden",
            "no Wine prefix found for the game",
        )
        .into(),
        GameProblem::SeveralPrefixes { candidates } => say!(
            "mehrere Prefixe möglich, einer muss gewählt werden: {}",
            "several prefixes are possible, one has to be chosen: {}",
            candidates.join(", ")
        ),
        GameProblem::Failed { message } => {
            say!("Laden fehlgeschlagen: {message}", "loading failed: {message}")
        }
        GameProblem::SeveralEmulators { candidates } => say!(
            "mehrere Emulatoren oder Profile haben einen Spielstand, einer muss gewählt werden: {}",
            "several emulators or profiles have a save, one has to be chosen: {}",
            candidates.join(", ")
        ),
        GameProblem::StartInEmulator { emulator } => say!(
            "das Spiel muss einmal in {emulator} gestartet werden",
            "the game has to be started once in {emulator}"
        ),
        GameProblem::BackupFailed { message } => {
            say!(
                "Sichern fehlgeschlagen: {message}",
                "backing up failed: {message}"
            )
        }
        GameProblem::PlaceMissing { place } => say!(
            "der Ort der Spielstände ist nicht da: {place}; bis dahin wird nichts gesichert oder geladen",
            "the place of the saves is not there: {place}; until it is, nothing is backed up or loaded"
        ),
        GameProblem::SeveralPlaces { candidates } => say!(
            "derselbe Spielstand liegt mit verschiedenem Inhalt an mehreren Orten; behalte nur einen: {}",
            "the same save lies in several places with different contents; keep only one: {}",
            candidates.join(", ")
        ),
    }
}

fn count(n: usize) -> String {
    match n {
        1 => pick("1 Datei", "1 file").into(),
        n => say!("{n} Dateien", "{n} files"),
    }
}

/// How the saves were found, as the web UI says it.
fn source(source: &str) -> &str {
    match source {
        "custom" => pick("eigenes Spiel", "custom game"),
        other => other,
    }
}

fn name(view: &GameView) -> String {
    match &view.title {
        Some(title) => format!("{title} ({})", view.report.game),
        None => view.report.game.clone(),
    }
}

/// Why a game is only backed up here although it is set to sync.
fn backup_reason(view: &GameView) -> Option<String> {
    if view.report.effective_mode == view.configured_mode {
        return None;
    }
    if view.report.proposed {
        return Some(
            pick(
                "eigenes Spiel, wartet auf Übernahme in der Web-UI",
                "custom game, waits to be taken over in the web UI",
            )
            .into(),
        );
    }
    view.report
        .foreign_sync
        .as_ref()
        .map(|f| say!("{} synchronisiert {} auch", "{} syncs {} too", f.tool, f.folder))
}

fn local_time(at: chrono::DateTime<chrono::Utc>) -> String {
    at.with_timezone(&chrono::Local)
        .format(pick("%d.%m.%Y %H:%M", "%Y-%m-%d %H:%M"))
        .to_string()
}

/// How to answer an open conflict on this PC.
fn conflict_command(game: &str) -> String {
    format!("spielstand-agent conflict \"{game}\" mine|theirs")
}

fn conflict_lines(game: &str, c: &OpenConflict) -> Vec<String> {
    let other = head_device(&c.theirs);
    let when = local_time(c.theirs.created_at);
    vec![
        say!(
            "Konflikt: Seit dem letzten Abgleich wurde hier und auf {other} gespielt. Beide Stände sind gesichert.",
            "Conflict: since the last sync the game was played here and on {other}. Both states are saved."
        ),
        pick(
            "  mine:   der Stand dieses PCs wird der aktuelle, für alle PCs",
            "  mine:   this PC's state becomes the current one, for every PC",
        )
        .into(),
        say!(
            "  theirs: der Stand von {other} vom {when} wird geladen; der Stand dieses PCs bleibt als Version",
            "  theirs: the state of {other} from {when} is loaded; this PC's state stays as a version"
        ),
        say!(
            "Wählen mit: {} (oder in der Web-UI, die die Dateien vergleicht)",
            "Choose with: {} (or in the web UI, which compares the files)",
            conflict_command(game)
        ),
    ]
}

fn game_line(view: &GameView) -> String {
    let mut parts = vec![mode(view.report.effective_mode).to_string()];
    if let Some(found) = &view.report.source {
        parts.push(source(found).to_string());
    }
    if !view.tracked {
        parts.push(pick("noch nicht gesichert", "not backed up yet").into());
    }
    let mut out = format!("{}  [{}]", name(view), parts.join(", "));
    if let Some(location) = &view.report.location {
        out.push_str(&format!("\n    {location}"));
    }
    if let Some(reason) = backup_reason(view) {
        out.push_str(&say!(
            "\n    nur sichern: {reason}",
            "\n    back up only: {reason}"
        ));
    }
    if let Some(p) = &view.report.problem {
        out.push_str(&say!("\n    unklar: {}", "\n    unclear: {}", problem(p)));
    }
    if let Some(c) = &view.conflict {
        out.push_str(&say!(
            "\n    Konflikt mit {}: wählen mit {}",
            "\n    conflict with {}: choose with {}",
            head_device(&c.theirs),
            conflict_command(&view.report.game)
        ));
    }
    out
}

pub fn games(games: &Games) -> String {
    let mut out = say!("{} – {} Spiele", "{} – {} games", games.device, games.games.len());
    if !games.online {
        out.push_str(pick(" (Server nicht erreichbar)", " (server not reachable)"));
    }
    for view in &games.games {
        out.push_str("\n\n");
        out.push_str(&game_line(view));
    }
    out
}

fn files(files: &[FoundFile]) -> String {
    files
        .iter()
        .map(|f| {
            say!(
                "  {}  ({})\n    gespeichert als {}",
                "  {}  ({})\n    stored as {}",
                f.path,
                bytes(f.size),
                f.portable
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn explained(e: &Explained) -> String {
    let v = &e.view;
    let mut out = vec![name(v)];
    out.push(say!(
        "Modus: {} (eingestellt: {})",
        "Mode: {} (set: {})",
        mode(v.report.effective_mode),
        mode(v.configured_mode)
    ));
    if let Some(reason) = backup_reason(v) {
        out.push(say!(
            "Nur sichern, weil: {reason}",
            "Back up only, because: {reason}"
        ));
    }
    if let Some(found) = &v.report.source {
        out.push(say!("Gefunden über: {}", "Found through: {}", source(found)));
    }
    if let Some(prefix) = &v.report.prefix {
        out.push(format!("Prefix: {prefix}"));
    }
    if let Some(p) = &v.report.problem {
        out.push(say!("Unklar: {}", "Unclear: {}", problem(p)));
    }
    if let Some(c) = &v.conflict {
        out.extend(conflict_lines(&v.report.game, c));
    } else {
        let stands = match (&e.head, &e.base) {
            (Some(head), Some(base)) if &head.id == base => pick("Auf dem neuesten Stand.", "Up to date."),
            (Some(_), Some(_)) => pick(
                "Der Server hat einen neueren Stand.",
                "The server has a newer state.",
            ),
            (Some(_), None) => pick(
                "Der Server hat einen Stand, dieser PC noch keinen.",
                "The server has a state, this PC has none yet.",
            ),
            (None, _) => pick(
                "Der Server hat noch keinen Stand.",
                "The server has no state yet.",
            ),
        };
        out.push(stands.into());
    }
    let is_unread = matches!(v.report.problem, Some(GameProblem::BackupFailed { .. }));
    if e.files.is_empty() && is_unread {
        // Not "no files": the problem says why they are not listed.
    } else if e.files.is_empty() {
        out.push(
            pick(
                "Keine Spielstand-Dateien auf diesem PC.",
                "No save files on this PC.",
            )
            .into(),
        );
    } else {
        out.push(format!("{}:\n{}", count(e.files.len()), files(&e.files)));
    }
    out.join("\n")
}

/// Why a game's saves were not touched, and what now.
pub fn not_loaded(refusal: gate::Refusal) -> &'static str {
    match refusal {
        gate::Refusal::GameRuns => pick(
            "Das Spiel läuft gerade; beende es zuerst. Solange es läuft, wird nichts geladen.",
            "The game is running; quit it first. Nothing is loaded while it runs.",
        ),
        gate::Refusal::Busy => pick(
            "Ein anderer Vorgang von Spielstand arbeitet gerade an diesem Spiel; es wurde nichts geändert.",
            "Another Spielstand process is working on this game; nothing was changed.",
        ),
        gate::Refusal::Changed => pick(
            "Die Spielstände haben sich währenddessen geändert; es wurde nichts geladen. Versuche es erneut.",
            "The saves changed meanwhile; nothing was loaded. Try again.",
        ),
    }
}

/// The notification for a game that starts without being in step with the server, as title and
/// body.
pub fn not_synced(game: &str, synced: &anyhow::Result<Outcome>) -> Option<(String, String)> {
    let (title, body) = match synced {
        Ok(Outcome::Offline) => (
            pick("Server nicht erreichbar", "server not reachable"),
            pick(
                "Gespielt wird der Stand auf diesem PC; abgeglichen wird später.",
                "You play the state on this PC; it is synced later.",
            )
            .to_string(),
        ),
        Ok(Outcome::WaitsForUpload) => (
            pick("noch nicht hochgeladen", "not uploaded yet"),
            pick(
                "Gespielt wird der Stand auf diesem PC; er ist gesichert und wird hochgeladen, sobald der \
                 Server ihn annimmt.",
                "You play the state on this PC; it is saved and goes up as soon as the server takes it.",
            )
            .to_string(),
        ),
        Ok(Outcome::GameRuns) => (
            pick("neuerer Stand nicht geladen", "newer state not loaded"),
            pick(
                "Das Spiel oder sein Emulator läuft schon; solange wird nichts geladen.",
                "The game or its emulator is running already; nothing is loaded while it is.",
            )
            .to_string(),
        ),
        Ok(_) => return None,
        Err(e) => (
            pick("Abgleich fehlgeschlagen", "sync failed"),
            gate::refusal(e).map_or_else(|| format!("{e:#}"), |r| not_loaded(r).to_string()),
        ),
    };
    Some((format!("{game}: {title}"), body))
}

/// What answering a conflict on the command line did.
pub fn answered(game: &str, outcome: &Outcome) -> String {
    match outcome {
        Outcome::Uploaded => say!(
            "{game}: Der Stand dieses PCs ist jetzt der aktuelle; die anderen PCs übernehmen ihn.",
            "{game}: this PC's state is the current one now; the other PCs take it over."
        ),
        Outcome::Loaded(_) => say!(
            "{game}: Der aktuelle Stand ist geladen; der bisherige Stand dieses PCs bleibt als Version.",
            "{game}: the current state is loaded; the state this PC had stays as a version."
        ),
        Outcome::Conflict { .. } => say!(
            "{game}: Inzwischen gibt es einen neueren Stand auf dem Server; nichts geändert. Sieh nach mit: \
             spielstand-agent explain \"{game}\"",
            "{game}: the server has a newer state by now; nothing was changed. Look with: \
             spielstand-agent explain \"{game}\""
        ),
        other => format!("{game}: {other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_like_people_write_them() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1536), "1.5 KB");
        assert_eq!(bytes(3 << 20), "3.0 MB");
    }

    #[test]
    fn answers_come_in_the_language_of_the_session() {
        let answer = || problem(&GameProblem::NoPrefix);
        assert_eq!(answer(), "kein Wine-Prefix für das Spiel gefunden");
        assert_eq!(
            crate::lang::in_english(answer),
            "no Wine prefix found for the game"
        );
    }
}
