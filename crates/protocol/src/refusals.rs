//! Why the server refuses a request, word for word, so the agent and the web UI can say it in
//! their own words.

pub const EVERY_DEVICE: &str = "this custom game is in effect on every device; change it in the web UI";
pub const OTHER_DEVICE: &str = "another device proposed a custom game of this name";
pub const KNOWN_GAME: &str = "a new-game proposal cannot use a name that already has versions; pass --extend to add places to a known game";
/// The head or the open branches changed after the web UI showed them.
pub const CHANGED: &str = "the game's state changed since it was shown; look again";
/// A device changed its proposal, or it was taken over, after the web UI showed it.
pub const PROPOSAL_CHANGED: &str = "the custom game changed since it was shown; look again";
