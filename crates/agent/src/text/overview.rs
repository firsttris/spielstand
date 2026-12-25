//! `spielstand-agent status` in words.

use crate::{
    lang::pick,
    overview::{Overview, Waiting},
    say,
    sync::head_device,
};

fn conflict(waiting: &Waiting) -> String {
    let game = &waiting.game;
    let name = waiting.title.as_ref().unwrap_or(game);
    let other = head_device(&waiting.theirs);
    say!(
        "{name}: hier und auf {other} gespielt. Behalte einen Stand:\n  spielstand-agent conflict \"{game}\" mine|theirs",
        "{name}: played here and on {other}. Keep one state:\n  spielstand-agent conflict \"{game}\" mine|theirs"
    )
}

pub fn overview(o: &Overview) -> String {
    let unreachable = pick(" (nicht erreichbar)", " (not reachable)");
    let lines = [
        format!("{:<12}{}", pick("Gerät:", "Device:"), o.device),
        format!(
            "{:<12}{}{}",
            "Server:",
            o.server,
            if o.online { "" } else { unreachable }
        ),
        format!("{:<12}{}", pick("Spiele:", "Games:"), o.games),
        format!("{:<12}{}", pick("Ausstehend:", "Pending:"), o.pending),
    ];
    let conflicts = o.conflicts.iter().map(|c| format!("\n{}", conflict(c)));
    lines.into_iter().chain(conflicts).collect::<Vec<_>>().join("\n")
}
