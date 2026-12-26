//! Where a version of a game goes on this device, or why that is not clear.

use std::path::PathBuf;

use spielstand_core::portable::{self, documents};
use spielstand_protocol::{GameProblem, VersionMeta};

use crate::{agent::Agent, disk, file_names::FileNames, home_documents, prefixes, settings, unclear};

impl Agent {
    /// [`Agent::prefix_for`], when every file of the version has a clear place here.
    pub fn place_for(&self, game: &str, meta: &VersionMeta) -> Result<Option<PathBuf>, GameProblem> {
        let prefix = self.prefix_for(game, meta)?;
        let targets = disk::targets(self.scanner.as_ref(), meta, prefix.as_deref());
        match targets.err().and_then(|e| unclear::problem_of(&e)) {
            Some(problem) => Err(problem),
            None => Ok(prefix),
        }
    }

    /// The prefix of `game` on this device, for a version with saves inside a prefix. For one with
    /// saves in the home's documents, which are the prefix's where the game is in one, that is asked
    /// too, but there may be none.
    pub fn prefix_for(&self, game: &str, meta: &VersionMeta) -> Result<Option<PathBuf>, GameProblem> {
        // A Switch game: the title's save folder in this device's emulator.
        if let Some(place) = self.scanner.emulator_place(game) {
            return place.map(|p| Some(p.dir));
        }
        let anchors = self.scanner.anchors();
        let has = |is_so: &dyn Fn(&str) -> bool| meta.files.iter().any(|f| is_so(&f.path));
        let needs_one = has(&|path| portable::windows::needs_prefix(path, &anchors));
        let may_have = anchors.windows.is_none() && has(&|path| documents::folder_of(path).is_some());
        if !needs_one && !may_have {
            return Ok(None);
        }
        let existing = |p: PathBuf| prefixes::is_wine_prefix(&p).then_some(p);
        let found = disk::fresh(self.scanner.as_ref(), game, &FileNames::of(meta)).ok();
        let is_at_home = |f: &disk::Found| {
            let saves = f.sources.iter().map(|s| s.path.as_path());
            f.prefix.is_none() && home_documents::has_saves(saves, &anchors)
        };
        if !needs_one && found.as_ref().is_some_and(is_at_home) {
            return Ok(None);
        }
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
        let prefix = prefixes::choose(prefixes::Candidates {
            current,
            chosen,
            hinted,
            laufzeit,
        })
        .or_else(|problem| match problem {
            GameProblem::NoPrefix => by_link.ok_or(problem),
            _ => Err(problem),
        });
        if !needs_one && prefix == Err(GameProblem::NoPrefix) {
            return Ok(None);
        }
        prefix.and_then(|prefix| match prefixes::is_wine_prefix(&prefix) {
            true => Ok(Some(prefix)),
            false => Err(GameProblem::PlaceMissing {
                place: prefix.display().to_string(),
            }),
        })
    }
}
