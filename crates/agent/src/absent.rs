//! Which games are not on this device at all. Another PC's state has no place here then, which is
//! as it should be and not something a person has to settle.

use spielstand_protocol::{GameProblem, GameReport};

use crate::{agent::Agent, emulators};

/// Whether the problem may be only that the game is not here. A missing folder with its full path
/// is a prefix the game is assigned to, or a load that did not end: the game was here.
fn may_mean_absent(problem: &GameProblem) -> bool {
    match problem {
        GameProblem::NoPrefix
        | GameProblem::StartInEmulator { .. }
        | GameProblem::SeveralEmulators { .. } => true,
        GameProblem::PlaceMissing { place } => !place.starts_with('/'),
        GameProblem::SeveralPrefixes { .. }
        | GameProblem::SeveralPlaces { .. }
        | GameProblem::Failed { .. }
        | GameProblem::BackupFailed { .. } => false,
    }
}

impl Agent {
    /// Marks the games whose problem is only that they are not on this device. The launchers are
    /// asked once, and only when a game has such a problem.
    pub(crate) fn mark_absent(&self, reports: &mut [GameReport]) {
        let mut doubtful: Vec<&mut GameReport> = reports
            .iter_mut()
            .filter(|r| r.location.is_none() && r.problem.as_ref().is_some_and(may_mean_absent))
            .collect();
        if doubtful.is_empty() {
            return;
        }
        let (installed, library) = (self.scanner.installed_games(), self.laufzeit_library());
        for report in &mut doubtful {
            let game = &report.game;
            // An emulator is here for every Switch game: whether it has this one is what counts.
            let is_here = match emulators::title_id(game) {
                Some(_) => {
                    installed.contains(game)
                        || self.scanner.title(game).is_some()
                        || self.settings().prefix_choices.contains_key(game)
                }
                None => self.is_here(game, &installed, &library),
            };
            report.absent = !is_here;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_drive_or_a_failure_is_never_a_game_that_is_not_here() {
        let missing = |place: &str| GameProblem::PlaceMissing { place: place.into() };
        assert!(may_mean_absent(&missing("steamapps/common/Hades")));
        assert!(!may_mean_absent(&missing("/run/media/deck/SD/Hades/pfx")));
        assert!(!may_mean_absent(&GameProblem::Failed {
            message: "disk full".into()
        }));
        assert!(!may_mean_absent(&GameProblem::SeveralPrefixes {
            candidates: vec![]
        }));
    }
}
