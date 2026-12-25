//! The Switch games that count as open while an emulator runs: every one with a save here, as
//! which title it plays is not visible. Finding them walks through every title's save folder,
//! too much for every look at the processes.

use std::time::{Duration, Instant};

/// How long the titles found once are used. One saved for the first time meanwhile is still not
/// written to: a write looks for the emulator itself (see `gate`).
const LATELY: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct OpenTitles(Option<(u32, Instant, Vec<String>)>);

impl OpenTitles {
    /// The titles open in the emulator that runs as `pid`, found with `find` when needed.
    pub fn of(&mut self, pid: u32, now: Instant, find: impl FnOnce() -> Vec<String>) -> &[String] {
        let known = self
            .0
            .take()
            .filter(|(p, at, _)| *p == pid && now.duration_since(*at) < LATELY);
        &self.0.insert(known.unwrap_or_else(|| (pid, now, find()))).2
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_titles_are_looked_for_once_a_minute_and_for_every_emulator_started() {
        let looks = std::cell::Cell::new(0);
        let find = || {
            looks.set(looks.get() + 1);
            vec![format!("Switch {}", looks.get())]
        };
        let start = Instant::now();
        let mut open = OpenTitles::default();
        assert_eq!(open.of(7, start, find), ["Switch 1"]);
        assert_eq!(open.of(7, start + Duration::from_secs(55), find), ["Switch 1"]);
        assert_eq!(open.of(7, start + LATELY, find), ["Switch 2"]);
        assert_eq!(open.of(8, start + LATELY, find), ["Switch 3"]);
    }
}
