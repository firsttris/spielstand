//! A game's versions as a graph of parents: what a version grew from, the nearest state several
//! versions share, and what was added on one side since then. Decided by `parent`, never by time.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// Version id → the versions it grew from. A version that is not a key (removed for good) ends
/// the walk there.
pub type Parents = BTreeMap<String, Vec<String>>;

/// `version` and everything it grew from, nearest first (breadth first).
pub fn lineage(parents: &Parents, version: &str) -> Vec<String> {
    let mut seen = BTreeSet::from([version.to_string()]);
    let mut order = vec![version.to_string()];
    let mut queue = VecDeque::from([version.to_string()]);
    while let Some(id) = queue.pop_front() {
        for parent in parents.get(&id).into_iter().flatten() {
            if seen.insert(parent.clone()) {
                order.push(parent.clone());
                queue.push_back(parent.clone());
            }
        }
    }
    order
}

/// The nearest version every one of `versions` grew from (or is), if any.
pub fn common_ancestor(parents: &Parents, versions: &[&str]) -> Option<String> {
    let (first, rest) = versions.split_first()?;
    let others: Vec<BTreeSet<String>> = rest
        .iter()
        .map(|v| lineage(parents, v).into_iter().collect())
        .collect();
    lineage(parents, first)
        .into_iter()
        .find(|id| others.iter().all(|o| o.contains(id)))
}

/// The versions `version` grew through since `ancestor`: itself and its ancestors that are not
/// `ancestor` or one of its ancestors.
pub fn since(parents: &Parents, version: &str, ancestor: &str) -> Vec<String> {
    let before: BTreeSet<String> = lineage(parents, ancestor).into_iter().collect();
    lineage(parents, version)
        .into_iter()
        .filter(|id| !before.contains(id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(edges: &[(&str, &[&str])]) -> Parents {
        edges
            .iter()
            .map(|(id, ps)| (id.to_string(), ps.iter().map(|p| p.to_string()).collect()))
            .collect()
    }

    #[test]
    fn two_sides_meet_at_their_fork() {
        // v1 ← v2 ← v3 (head), v2 ← b1 ← b2 (branch)
        let g = graph(&[
            ("v1", &[]),
            ("v2", &["v1"]),
            ("v3", &["v2"]),
            ("b1", &["v2"]),
            ("b2", &["b1"]),
        ]);
        assert_eq!(common_ancestor(&g, &["v3", "b2"]).as_deref(), Some("v2"));
        assert_eq!(since(&g, "b2", "v2"), ["b2", "b1"]);
        assert_eq!(since(&g, "v3", "v2"), ["v3"]);
    }

    #[test]
    fn unrelated_states_have_no_ancestor() {
        // A PC's first state has no parent; imported history may stand apart too.
        let g = graph(&[("v1", &[]), ("v2", &["v1"]), ("n1", &[])]);
        assert_eq!(common_ancestor(&g, &["v2", "n1"]), None);
    }

    #[test]
    fn a_removed_version_ends_the_walk() {
        // v1 was removed for good: v2 still names it, but nothing is known beyond.
        let g = graph(&[("v2", &["v1"]), ("v3", &["v2"]), ("b1", &["v2"])]);
        assert_eq!(lineage(&g, "v3"), ["v3", "v2", "v1"]);
        assert_eq!(common_ancestor(&g, &["v3", "b1"]).as_deref(), Some("v2"));
    }

    #[test]
    fn a_version_with_two_parents_holds_both_lines() {
        // m merged v3 and b1; a later branch from b1 meets m at b1.
        let g = graph(&[
            ("v2", &[]),
            ("v3", &["v2"]),
            ("b1", &["v2"]),
            ("m", &["v3", "b1"]),
            ("m2", &["m"]),
            ("b2", &["b1"]),
        ]);
        assert_eq!(common_ancestor(&g, &["m2", "b2"]).as_deref(), Some("b1"));
        let mut grew = since(&g, "m2", "b1");
        grew.sort();
        assert_eq!(grew, ["m", "m2", "v3"]);
    }
}
