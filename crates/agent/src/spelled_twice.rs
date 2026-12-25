//! A folder of a Wine prefix that is there in two spellings (`My Games`, `my games`). The game reads
//! only one of them, and nothing on the disk says which. So it is a question, unless one has all that
//! is in the other, or the version the disk holds has both (it comes from such a PC, and stays so).

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
};

use spielstand_core::pack::Source;
use spielstand_protocol::GameProblem;

use crate::{
    disk::{in_prefix, real_path},
    each_once::same_content,
    file_names::Known,
};

/// The folders above `files` by their name in lower case, those with more than one spelling and the
/// topmost first.
fn spelled_twice(files: &[(usize, PathBuf)]) -> Option<BTreeSet<PathBuf>> {
    let folders: HashSet<&Path> = files.iter().filter_map(|(_, file)| file.parent()).collect();
    let folders: HashSet<&Path> = folders.into_iter().flat_map(Path::ancestors).collect();
    let mut spellings: HashMap<String, BTreeSet<PathBuf>> = HashMap::new();
    for folder in folders {
        let name = folder.to_string_lossy().to_lowercase();
        spellings.entry(name).or_default().insert(folder.into());
    }
    let twice = spellings.into_iter().filter(|(_, folders)| folders.len() > 1);
    twice
        .min_by_key(|(name, _)| (name.split('/').count(), name.clone()))
        .map(|(_, folders)| folders)
}

type Held = BTreeMap<String, (usize, PathBuf)>;

/// What is in `folder`, by its name below it.
fn held_in(folder: &Path, files: &[(usize, PathBuf)]) -> Held {
    let below = files.iter().filter_map(|(i, file)| {
        let rest = file.strip_prefix(folder).ok()?;
        Some((rest.to_string_lossy().to_lowercase(), (*i, file.clone())))
    });
    below.collect()
}

fn has_all_of(fuller: &Held, other: &Held) -> bool {
    let is_there = |(name, (_, file)): (&String, &(usize, PathBuf))| {
        fuller.get(name).is_some_and(|(_, same)| same_content(same, file))
    };
    other.iter().all(is_there)
}

/// `sources` without what is in a folder whose other spelling has it as well; the problem, if it is not
/// clear which of the spellings the game uses.
pub(crate) fn one_folder(
    sources: Vec<Source>,
    prefix: Option<&Path>,
    known: &Known<'_>,
) -> (Vec<Source>, Option<GameProblem>) {
    let Some(prefix) = prefix.filter(|_| !cfg!(windows)) else {
        return (sources, None);
    };
    let in_wine = sources
        .iter()
        .enumerate()
        .filter(|(_, s)| in_prefix(&s.path, prefix));
    let mut files: Vec<(usize, PathBuf)> = in_wine.map(|(i, s)| (i, real_path(&s.path))).collect();
    // A version with both spellings has them of every folder below, too.
    files.retain(|(_, file)| !known.has_in_two_spellings(file));
    let mut left_out: HashSet<usize> = HashSet::new();
    while let Some(folders) = spelled_twice(&files) {
        let held: Vec<(bool, Held)> = folders
            .iter()
            .map(|folder| (known.has_folder(folder), held_in(folder, &files)))
            .collect();
        let Some((_, fuller)) = held.iter().max_by_key(|(known, held)| (held.len(), *known)) else {
            break;
        };
        if !held.iter().all(|(_, other)| has_all_of(fuller, other)) {
            let of_each = held.iter().filter_map(|(_, held)| held.values().next());
            let candidates =
                of_each.filter_map(|(i, _)| Some(sources[*i].path.parent()?.display().to_string()));
            let problem = GameProblem::SeveralPlaces {
                candidates: candidates.collect(),
            };
            return (sources, Some(problem));
        }
        let stay: HashSet<usize> = fuller.values().map(|(i, _)| *i).collect();
        let others: HashSet<usize> = held
            .iter()
            .flat_map(|(_, held)| held.values().map(|(i, _)| *i))
            .collect();
        left_out.extend(others.difference(&stay));
        files.retain(|(i, _)| !left_out.contains(i));
    }
    let kept = sources
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !left_out.contains(i));
    (kept.map(|(_, source)| source).collect(), None)
}
