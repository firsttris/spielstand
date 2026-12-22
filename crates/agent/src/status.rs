//! What the person at the PC can see of the agent at a glance: whether it is connected, what it
//! works on, open conflicts and problems, what waits in the outbox, what it synced lately. The
//! flows write it as they go; the tray icon ([`crate::tray`]) shows it. Without a tray nobody
//! reads it, and writing it costs a lock and a comparison.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use chrono::NaiveDateTime;
use spielstand_protocol::GameProblem;
use tokio::sync::watch;

use crate::sync::Outcome;

/// Something the agent does right now that the person may want to know about.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Work {
    Upload(String),
    Load(String),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// The live connection to the server is up.
    pub connected: bool,
    /// What runs right now, with how many flows do it (two flows can upload at once).
    pub working: BTreeMap<Work, usize>,
    /// Games whose state on this PC is an unresolved branch on the server.
    pub conflicts: BTreeSet<String>,
    /// Why a game cannot be synced here, as the web UI shows it.
    pub problems: BTreeMap<String, GameProblem>,
    /// Versions waiting for upload, per game.
    pub outbox: BTreeMap<String, usize>,
    /// The games whose state on this PC changed last (backed up or loaded), newest first, in
    /// local time.
    pub recent: Vec<(String, NaiveDateTime)>,
}

/// Where the flows write the [`Status`]; readers subscribe and are woken on changes only.
#[derive(Clone)]
pub struct Feed(Arc<watch::Sender<Status>>);

impl Default for Feed {
    fn default() -> Self {
        Self(Arc::new(watch::channel(Status::default()).0))
    }
}

/// Held while a piece of [`Work`] runs; dropping it ends it, also on an early return.
pub struct Busy {
    feed: Feed,
    work: Work,
}

impl Drop for Busy {
    fn drop(&mut self) {
        let work = self.work.clone();
        self.feed.update(|s| finish(s, &work));
    }
}

fn finish(status: &mut Status, work: &Work) {
    if let Some(count) = status.working.get_mut(work) {
        *count -= 1;
        if *count == 0 {
            status.working.remove(work);
        }
    }
}

impl Feed {
    /// Applies `change`; readers are woken only when the status really changed.
    pub fn update(&self, change: impl FnOnce(&mut Status)) {
        self.0.send_if_modified(|status| {
            let before = status.clone();
            change(status);
            *status != before
        });
    }

    pub fn subscribe(&self) -> watch::Receiver<Status> {
        self.0.subscribe()
    }

    pub fn busy(&self, work: Work) -> Busy {
        let started = work.clone();
        self.update(|s| *s.working.entry(started).or_default() += 1);
        Busy {
            feed: self.clone(),
            work,
        }
    }

    pub fn set_conflict(&self, game: &str, open: Option<bool>) {
        match open {
            Some(true) => self.update(|s| {
                s.conflicts.insert(game.to_string());
            }),
            Some(false) => self.update(|s| {
                s.conflicts.remove(game);
            }),
            None => {}
        }
    }
}

/// Whether a conflict is open for a game after a flow ran: `was_open` is whether the game's
/// base was an open branch before, `base_moved` whether the flow changed the base. `None` when
/// the flow could not tell (offline, or nothing was decided yet). A conflict ends when this PC loads another state, its own
/// state becomes the current one, or the disk turns out to hold the current state already.
pub fn conflict_after(outcome: &Outcome, was_open: bool, base_moved: bool) -> Option<bool> {
    match outcome {
        Outcome::Conflict { .. } => Some(true),
        Outcome::Offline | Outcome::WaitsForUpload | Outcome::GameRuns => None,
        Outcome::Loaded(_) | Outcome::Uploaded => Some(false),
        Outcome::UpToDate | Outcome::SkippedSteamCloud => Some(was_open && !base_moved),
    }
}

/// The outbox as the status counts it: versions per game.
pub fn outbox<'a>(games: impl IntoIterator<Item = &'a str>) -> BTreeMap<String, usize> {
    games.into_iter().fold(BTreeMap::new(), |mut counts, game| {
        *counts.entry(game.to_string()).or_default() += 1;
        counts
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_ends_when_its_guard_is_dropped_also_when_two_flows_do_it() {
        let feed = Feed::default();
        let first = feed.busy(Work::Upload("Hades".into()));
        let second = feed.busy(Work::Upload("Hades".into()));
        drop(first);
        assert_eq!(feed.subscribe().borrow().working.len(), 1);
        drop(second);
        assert!(feed.subscribe().borrow().working.is_empty());
    }

    #[test]
    fn readers_are_woken_only_by_real_changes() {
        let feed = Feed::default();
        let mut reader = feed.subscribe();
        feed.update(|s| s.connected = false);
        assert!(!reader.has_changed().unwrap());
        feed.update(|s| s.connected = true);
        assert!(reader.has_changed().unwrap());
        reader.mark_unchanged();
        feed.set_conflict("Hades", None);
        assert!(!reader.has_changed().unwrap());
        feed.set_conflict("Hades", Some(true));
        assert!(reader.borrow_and_update().conflicts.contains("Hades"));
        feed.set_conflict("Hades", Some(false));
        assert!(reader.borrow().conflicts.is_empty());
    }

    #[test]
    fn a_conflict_stays_until_this_pc_moves_on() {
        let conflict = Outcome::Conflict { head: "v2".into() };
        assert_eq!(conflict_after(&conflict, false, false), Some(true));
        // Offline nothing is known: the icon keeps what it showed
        assert_eq!(conflict_after(&Outcome::Offline, true, false), None);
        // Loading the other state or making this one current resolves it
        assert_eq!(
            conflict_after(&Outcome::Loaded("v2".into()), true, true),
            Some(false)
        );
        assert_eq!(conflict_after(&Outcome::Uploaded, true, false), Some(false));
        // Back up only plans nothing on an open branch: it stays open
        assert_eq!(conflict_after(&Outcome::UpToDate, true, false), Some(true));
        // The disk holds the current state already (adopted): resolved
        assert_eq!(conflict_after(&Outcome::UpToDate, true, true), Some(false));
        assert_eq!(conflict_after(&Outcome::UpToDate, false, false), Some(false));
    }

    #[test]
    fn the_outbox_is_counted_per_game() {
        let counted = outbox(["Hades", "Celeste", "Hades"]);
        assert_eq!(counted.get("Hades"), Some(&2));
        assert_eq!(counted.get("Celeste"), Some(&1));
    }
}
