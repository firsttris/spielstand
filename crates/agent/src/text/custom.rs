//! Answers about custom games, choices and what the server refuses.

use spielstand_core::custom::{Invalid, MAX_BYTES, MAX_FILES, MAX_PATH_BYTES, MAX_PATHS, TooMuch};
use spielstand_protocol::{CustomGame, refusals};

use super::{bytes, count, files};
use crate::{
    choices,
    client::Refused,
    custom::{Preview, Refusal},
    lang::pick,
    say,
};

/// A PC proposes only new games; more places for a known one are added in the web UI.
fn known_game() -> &'static str {
    pick(
        "Dieses Spiel ist schon bekannt (im Manifest oder mit Versionen auf dem Server). Ein PC schlägt nur \
         neue Spiele vor; liegen die Spielstände hier woanders, trage den Ort in der Web-UI ein \
         (Einstellungen → Eigene Spiele, „Ergänzt ein Spiel des Manifests“).",
        "This game is known already (in the manifest or with versions on the server). A PC proposes only new \
         games; if the saves lie elsewhere here, add the place in the web UI (Settings → Custom games, \
         “Adds to a game of the manifest”).",
    )
}

pub fn custom_games(games: &[CustomGame], proposed: &[String]) -> String {
    if games.is_empty() {
        return pick("Keine eigenen Spiele.", "No custom games.").into();
    }
    games
        .iter()
        .map(|g| {
            let scope = match proposed.contains(&g.name) {
                true => pick(
                    "nur dieser PC, wartet auf Übernahme",
                    "this PC only, waits to be taken over",
                ),
                false => pick("alle PCs", "every PC"),
            };
            let kind = if g.extend {
                pick(", ergänzt ein bekanntes Spiel", ", adds to a known game")
            } else {
                ""
            };
            format!("{} ({scope}{kind})\n  {}", g.name, g.files.join("\n  "))
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn preview(p: &Preview) -> String {
    format!(
        "{}: {}, {}\n{}",
        p.game.name,
        count(p.files.len()),
        bytes(p.total_bytes),
        files(&p.files)
    )
}

fn invalid(e: &Invalid) -> String {
    match e {
        Invalid::NoName => pick("Der Name fehlt.", "The name is missing.").into(),
        Invalid::SwitchName => pick(
            "Namen der Form „Switch <Title-ID>“ gehören den Switch-Spielen.",
            "Names like “Switch <title ID>” belong to the Switch games.",
        )
        .into(),
        Invalid::NoPaths => pick("Es fehlt ein Pfad (--path).", "A path is missing (--path).").into(),
        Invalid::TooManyPaths => say!("Höchstens {MAX_PATHS} Pfade.", "At most {MAX_PATHS} paths."),
        Invalid::PathTooLong => say!(
            "Ein Pfad hat höchstens {MAX_PATH_BYTES} Zeichen.",
            "A path has at most {MAX_PATH_BYTES} characters."
        ),
        Invalid::NoAnchor(p) => say!(
            "{p}: Ein Pfad beginnt mit einem Platzhalter wie <home>, <xdgData> oder <winAppData>.",
            "{p}: a path begins with a placeholder such as <home>, <xdgData> or <winAppData>."
        ),
        Invalid::TooBroad(p) => say!(
            "{p}: Nach dem Platzhalter muss ein Ordner mit Namen stehen, kein Muster.",
            "{p}: after the placeholder comes a folder with a name, not a pattern."
        ),
        Invalid::Parent(p) => say!("{p}: „..“ ist nicht erlaubt.", "{p}: “..” is not allowed."),
        Invalid::Protected(p) => say!(
            "{p}: Hier liegen Schlüssel, Passwörter oder was von selbst startet, keine Spielstände.",
            "{p}: here lie keys, passwords or what starts by itself, not saves."
        ),
        Invalid::InstallDir(d) => say!(
            "{d}: Ein Installationsordner ist ein einzelner Ordnername.",
            "{d}: an install folder is a single folder name."
        ),
    }
}

pub fn refusal(r: &Refusal) -> String {
    match r {
        Refusal::Invalid(e) => invalid(e),
        Refusal::InManifest => known_game().into(),
        Refusal::Empty => pick(
            "Die Pfade passen auf keine Datei auf diesem PC. Gibt es noch keinen Spielstand, erlaubt \
             --allow-empty das Eintragen trotzdem.",
            "The paths match no file on this PC. If there is no save yet, --allow-empty lets you add it \
             anyway.",
        )
        .into(),
        Refusal::Unreadable(why) => say!(
            "Was die Pfade treffen, lässt sich nicht lesen: {why}",
            "What the paths match cannot be read: {why}"
        ),
        Refusal::TooMuch(TooMuch::Files(n)) => say!(
            "{n} Dateien sind zu viele (höchstens {MAX_FILES}); der Pfad fasst mehr als Spielstände.",
            "{n} files are too many (at most {MAX_FILES}); the path catches more than saves."
        ),
        Refusal::TooMuch(TooMuch::Bytes(n)) => say!(
            "{} sind zu viel (höchstens {}); der Pfad fasst mehr als Spielstände.",
            "{} is too much (at most {}); the path catches more than saves.",
            bytes(*n),
            bytes(MAX_BYTES)
        ),
        Refusal::Overlap { file, game } => say!(
            "{file} gehört schon zu {game}.",
            "{file} belongs to {game} already."
        ),
    }
}

pub fn choice_refusal(r: &choices::Refusal) -> String {
    match r {
        choices::Refusal::Missing(p) => say!("{} gibt es nicht.", "{} does not exist.", p.display()),
        choices::Refusal::NotAPrefix(p) => {
            say!(
                "{} ist kein Wine-Prefix.",
                "{} is not a Wine prefix.",
                p.display()
            )
        }
        choices::Refusal::NotACandidate(c) if c.is_empty() => pick(
            "Auf diesem PC hat kein Emulator einen Spielstand dieses Spiels.",
            "No emulator on this PC has a save of this game.",
        )
        .into(),
        choices::Refusal::NotACandidate(c) => {
            say!("Zur Wahl stehen: {}", "Choose one of: {}", c.join(", "))
        }
    }
}

/// A refusal from the server, in the words of the command line.
pub fn refused(r: &Refused) -> String {
    match r.status {
        409 if r.message == refusals::EVERY_DEVICE => pick(
            "Dieses eigene Spiel gilt für alle PCs; ändern oder entfernen lässt es sich in der Web-UI.",
            "This custom game is in effect on every PC; change or remove it in the web UI.",
        )
        .into(),
        409 if r.message == refusals::OTHER_DEVICE => pick(
            "Ein anderer PC hat schon ein eigenes Spiel dieses Namens vorgeschlagen.",
            "Another PC has proposed a custom game of this name already.",
        )
        .into(),
        409 if r.message == refusals::KNOWN_GAME => known_game().into(),
        404 => pick(
            "Das gibt es auf dem Server nicht.",
            "The server has no such thing.",
        )
        .into(),
        401 => pick(
            "Der Server kennt diesen PC nicht mehr; koppele ihn neu (spielstand-agent pair).",
            "The server does not know this PC any more; pair it again (spielstand-agent pair).",
        )
        .into(),
        _ => say!("Der Server lehnt ab: {}", "The server refuses: {}", r.message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_from_the_server_is_explained() {
        let r = Refused {
            status: 409,
            code: None,
            message: "this custom game is in effect on every device; change it in the web UI".into(),
        };
        assert!(refused(&r).contains("Web-UI"));
        assert!(crate::lang::in_english(|| refused(&r)).contains("in the web UI"));
    }
}
