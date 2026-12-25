//! Where a version of a game goes on this device, or why that is not clear.

use std::path::PathBuf;

use spielstand_core::portable;
use spielstand_protocol::{GameProblem, VersionMeta};

use crate::{agent::Agent, disk, file_names::FileNames, prefixes, settings, unclear};

impl Agent {
    /// [`Agent::prefix_for`], when every file of the version has a clear place here.
    pub fn place_for(&self, game: &str, meta: &VersionMeta) -> Result<Option<PathBuf>, GameProblem> {
        let prefix = self.prefix_for(game, meta)?;
        let targets = disk::targets(meta, &self.scanner.anchors(), prefix.as_deref());
        match targets.err().and_then(|e| unclear::problem_of(&e)) {
            Some(problem) => Err(problem),
            None => Ok(prefix),
        }
    }

    /// The prefix of `game` on this device, for a version with saves inside a prefix.
    pub fn prefix_for(&self, game: &str, meta: &VersionMeta) -> Result<Option<PathBuf>, GameProblem> {
        // A Switch game: the title's save folder in this device's emulator.
        if let Some(place) = self.scanner.emulator_place(game) {
            return place.map(|p| Some(p.dir));
        }
        let anchors = self.scanner.anchors();
        if !meta
            .files
            .iter()
            .any(|f| portable::windows::needs_prefix(&f.path, &anchors))
        {
            return Ok(None);
        }
        let existing = |p: PathBuf| prefixes::is_wine_prefix(&p).then_some(p);
        let found = disk::fresh(self.scanner.as_ref(), game, &FileNames::of(meta)).ok();
        let found = found.and_then(|f| Some((f.prefix?, f.sources)));
        // Saves a link leads to are in every prefix with that link: they only tell when nothing else
        // does.
        let (current, by_link) = match found {
            Some((prefix, sources)) => {
                let real = disk::real_path(&prefix);
                match sources
                    .iter()
                    .any(|s| disk::real_path(&s.path).starts_with(&real))
                {
                    true => (Some(prefix), None),
                    false => (None, Some(prefix)),
                }
            }
            None => (None, None),
        };
        let chosen = settings::chosen_prefix(&self.settings(), game, &self.home());
        let hinted = meta
            .prefix
            .as_deref()
            .and_then(|hint| portable::from_portable(hint, &anchors))
            .and_then(existing);
        let laufzeit = settings::laufzeit_prefixes(
            &self.sources.laufzeit_games().unwrap_or_default(),
            self.scanner.as_ref(),
            game,
        );
        prefixes::choose(prefixes::Candidates {
            current,
            chosen,
            hinted,
            laufzeit,
        })
        .or_else(|problem| match problem {
            GameProblem::NoPrefix => by_link.ok_or(problem),
            _ => Err(problem),
        })
        .and_then(|prefix| match prefixes::is_wine_prefix(&prefix) {
            true => Ok(Some(prefix)),
            false => Err(GameProblem::PlaceMissing {
                place: prefix.display().to_string(),
            }),
        })
    }
}
