//! How the agent talks to the person at the PC.

use std::time::Duration;

use async_trait::async_trait;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Mine,
    Theirs,
    NoAnswer,
}

/// How the agent talks to the person at the PC (desktop notifications in the real agent).
#[async_trait]
pub trait Ui: Send + Sync {
    async fn ask_conflict(&self, game: &str, other_device: &str, timeout: Duration) -> Choice;
    async fn warn_playing_elsewhere(&self, game: &str, device: &str);
    async fn info(&self, title: &str, body: &str);
}

/// A `Ui` that never answers; questions fall back to keeping the local state.
pub struct Silent;

#[async_trait]
impl Ui for Silent {
    async fn ask_conflict(&self, _: &str, _: &str, _: Duration) -> Choice {
        Choice::NoAnswer
    }
    async fn warn_playing_elsewhere(&self, _: &str, _: &str) {}
    async fn info(&self, _: &str, _: &str) {}
}
