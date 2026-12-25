//! What keeps a game from being backed up here, and how it is said: a place that is missing or
//! could be several (see [`Unclear`]), or a backup that fails again and again. Either way the
//! flow ends in an error, so nothing is uploaded or written for the game.

use std::fmt;

use spielstand_protocol::{DeviceReport, GameProblem};

use crate::{agent::Agent, disk::UnstableSnapshot, lookup::OddName, text};

/// Where a game's saves are, or go, is missing or not clear.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unclear(pub GameProblem);

impl fmt::Display for Unclear {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&text::problem(&self.0))
    }
}

impl std::error::Error for Unclear {}

/// The problem an error stands for, if it is one.
pub(crate) fn problem_of(e: &anyhow::Error) -> Option<GameProblem> {
    let is_odd_name = |e: &(dyn std::error::Error + 'static)| {
        e.downcast_ref::<std::io::Error>().is_some_and(OddName::is_in)
    };
    if let Some(unclear) = e.downcast_ref::<Unclear>() {
        return Some(unclear.0.clone());
    }
    let message = e.chain().any(is_odd_name).then(|| format!("{e:#}"))?;
    Some(GameProblem::BackupFailed { message })
}

/// The first failure may be chance: a file that was just being replaced, a drive waking up.
const FAILURES: u32 = 2;

/// Whether the problem ends when the game's saves are read and backed up again; others end with
/// a load.
fn ends_with_a_backup(problem: &GameProblem) -> bool {
    match problem {
        GameProblem::BackupFailed { .. }
        | GameProblem::PlaceMissing { .. }
        | GameProblem::SeveralPlaces { .. }
        | GameProblem::SeveralEmulators { .. } => true,
        GameProblem::NoPrefix
        | GameProblem::SeveralPrefixes { .. }
        | GameProblem::Failed { .. }
        | GameProblem::StartInEmulator { .. } => false,
    }
}

impl Agent {
    /// Looking at a game's saves or backing them up failed.
    pub(crate) fn backup_failed(&self, game: &str, e: &anyhow::Error) {
        if let Some(problem) = problem_of(e) {
            return self.set_problem(game, Some(problem));
        }
        // A save that is being written right now is looked at again soon.
        if e.downcast_ref::<UnstableSnapshot>().is_some() {
            return;
        }
        let failures = {
            let mut failures = self.failures.lock().unwrap();
            let n = failures.entry(game.to_string()).or_default();
            *n += 1;
            *n
        };
        if failures >= FAILURES {
            let message = format!("{e:#}");
            self.set_problem(game, Some(GameProblem::BackupFailed { message }));
        }
    }

    /// The game's saves were read, and are backed up as far as they need to be.
    pub(crate) fn backup_works(&self, game: &str) {
        self.failures.lock().unwrap().remove(game);
        if self.problem(game).is_some_and(|p| ends_with_a_backup(&p)) {
            self.set_problem(game, None);
        }
    }
}

/// `report` for a server that does not know the newer problems, and refuses a report with one:
/// they are said as the failure it knows.
pub(crate) fn for_an_older_server(mut report: DeviceReport) -> DeviceReport {
    for game in &mut report.games {
        let newer = game.problem.take_if(|p| {
            matches!(
                p,
                GameProblem::BackupFailed { .. }
                    | GameProblem::PlaceMissing { .. }
                    | GameProblem::SeveralPlaces { .. }
            )
        });
        if let Some(problem) = newer {
            let message = text::problem(&problem);
            game.problem = Some(GameProblem::Failed { message });
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_server_gets_only_the_problems_it_knows() {
        let games = serde_json::json!([
            { "game": "A", "effectiveMode": "sync", "problem": { "kind": "placeMissing", "place": "/sd" } },
            { "game": "B", "effectiveMode": "sync", "problem": { "kind": "noPrefix" } },
            { "game": "C", "effectiveMode": "sync" },
        ]);
        let report = serde_json::json!({ "stellwerkAgent": false, "laufzeit": false, "games": games });
        let report = for_an_older_server(serde_json::from_value(report).unwrap());
        let problems: Vec<Option<GameProblem>> = report.games.into_iter().map(|g| g.problem).collect();
        let [a, b, c] = problems.try_into().unwrap();
        assert!(matches!(a, Some(GameProblem::Failed { message }) if message.contains("/sd")));
        assert_eq!((b, c), (Some(GameProblem::NoPrefix), None));
    }
}
