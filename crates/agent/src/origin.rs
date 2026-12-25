//! Where the saves of a game's base were found, and what a save found elsewhere is.
//!
//! A version says nothing about the folder it came from, but which folder counts can change by
//! itself: another profile is chosen in an emulator, a prefix or a drive is gone and an old save in
//! another one is found instead. What lies there does not follow on the base. So it never becomes
//! the state of all PCs on its own: it is a state without a parent, which the server keeps next to
//! the head as a question; and between two profiles that both have a save, the person is asked
//! before anything is backed up at all.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use spielstand_core::{pack::Source, portable, steam};
use spielstand_protocol::GameProblem;

use crate::{
    disk::real_path,
    emulators,
    engine::Scanner,
    store::{Base, Store},
    unclear::Unclear,
};

/// By the anchor of the portable paths (`<prefix>`, `<switch>`, a game's folder in a store root)
/// the folder it is on this disk. The home folder is always there, so it is left out.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Origins(BTreeMap<String, PathBuf>);

impl Origins {
    /// `place` is the prefix the saves are in; for a Switch game its save folder, also an empty one.
    pub fn of(game: &str, sources: &[Source], place: Option<&Path>) -> Self {
        let switch = place.filter(|_| emulators::title_id(game).is_some());
        let switch = switch.map(|dir| (portable::SWITCH.to_string(), real_path(dir)));
        let is_switch = switch.is_some();
        let found = sources.iter().filter_map(|s| {
            // Whatever it is called; not a file a link in the prefix leads to, which is where it is
            // whatever the prefix.
            let prefix = place.filter(|_| !is_switch).map(real_path);
            if let Some(prefix) = prefix.filter(|prefix| real_path(&s.path).starts_with(prefix)) {
                return Some((portable::PREFIX.to_string(), prefix));
            }
            if portable::is_in_prefix(&s.portable) {
                return None;
            }
            let (anchor, below) = steam::split_at_root(&s.portable)?;
            let up = below.split('/').filter(|part| !part.is_empty()).count();
            Some((anchor.to_string(), real_path(s.path.ancestors().nth(up)?)))
        });
        Self(switch.into_iter().chain(found).collect())
    }
}

/// What the saves on the disk are to the base.
#[derive(Debug, PartialEq, Eq)]
enum Relation {
    /// In the places known: the base, or what became of it.
    Follows,
    /// In another place, or without a part of them.
    Apart,
    /// Another profile's save, while the one known is still there.
    Question(GameProblem),
}

fn relation(scanner: &dyn Scanner, game: &str, known: &Origins, now: &Origins) -> Relation {
    if let (Some(old), Some(new)) = (known.0.get(portable::SWITCH), now.0.get(portable::SWITCH))
        && old != new
    {
        let chosen = scanner.is_chosen(game, new);
        let kept = emulators::files_in(old).is_ok_and(|files| !files.is_empty());
        return match kept && !chosen {
            true => Relation::Question(GameProblem::SeveralEmulators {
                candidates: [old, new].map(|d| d.display().to_string()).to_vec(),
            }),
            false => Relation::Apart,
        };
    }
    let same = known.0.iter().all(|(anchor, old)| match now.0.get(anchor) {
        Some(new) => new == old,
        // Deleted, or on a drive that is not there.
        None => old.exists(),
    });
    match same {
        true => Relation::Follows,
        false => Relation::Apart,
    }
}

/// The disk as a flow found it.
#[derive(Clone, Copy)]
pub(crate) struct Here<'a> {
    pub scanner: &'a dyn Scanner,
    pub game: &'a str,
    pub sources: &'a [Source],
    pub place: Option<&'a Path>,
    pub content_hash: Option<&'a str>,
}

/// The base of what is on the disk: `base`, or none when that belongs to other saves, which is
/// remembered. An error ([`Unclear`]) when it is a question.
pub(crate) async fn base_of(
    store: &Store,
    here: Here<'_>,
    base: Option<Base>,
) -> anyhow::Result<Option<Base>> {
    let Some(base) = base else { return Ok(None) };
    let now = Origins::of(here.game, here.sources, here.place);
    let known = store.origins(here.game).await?;
    let same_content = here.content_hash == Some(base.content_hash.as_str());
    if same_content {
        // Moved with everything in it, or loaded there.
        if known.as_ref() != Some(&now) {
            store.set_origins(here.game, &base.version, &now).await?;
        }
        return Ok(Some(base));
    }
    let Some(known) = known else { return Ok(Some(base)) };
    // Without saves there is nothing to take for something else, unless this place was chosen: then
    // the state on the server belongs there.
    let counts = here.content_hash.is_some()
        || now
            .0
            .get(portable::SWITCH)
            .is_some_and(|dir| here.scanner.is_chosen(here.game, dir));
    match relation(here.scanner, here.game, &known, &now) {
        Relation::Question(problem) => Err(Unclear(problem).into()),
        Relation::Apart if counts => {
            tracing::warn!(
                "{}: the saves are in another place than before, a state of their own",
                here.game
            );
            store.forget_base(here.game, &base.version).await?;
            Ok(None)
        }
        Relation::Apart | Relation::Follows => Ok(Some(base)),
    }
}
