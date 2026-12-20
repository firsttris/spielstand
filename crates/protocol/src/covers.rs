//! Cover art in the web UI: where a game's cover comes from, the SteamGridDB key and the picker.

use serde::{Deserialize, Serialize};

shared! {

    /// Where the cover a game shows comes from.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum CoverOrigin {
        /// None yet: the tile with initials.
        None,
        Steam,
        /// SteamGridDB, found by the game's Steam id or an exact match of its name.
        SteamGridDb,
        /// Chosen by hand in the web UI; the automatic fetch never replaces it.
        Chosen,
        /// Removed by hand: the tile stays and nothing is fetched for the game.
        Removed,
    }

    /// Whether the server has a SteamGridDB key. The key itself never leaves the server.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum CoverKeyState {
        None,
        /// Entered in the web UI and stored on the server.
        Saved,
        /// Set by `SPIELSTAND_STEAMGRIDDB_KEY`; changed only there.
        Environment,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct SteamGridDbStatus {
        pub key: CoverKeyState,
        /// Covers are fetched at all (`SPIELSTAND_COVERS`).
        pub enabled: bool,
        /// SteamGridDB refused the key the last time it was used.
        pub rejected: bool,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct SteamGridDbKey {
        pub key: String,
    }

    /// A game SteamGridDB knows, found by name in the picker.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct CoverGameHit {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        pub id: u64,
        pub name: String,
        pub year: Option<i32>,
        pub verified: bool,
    }

    /// One portrait cover of a SteamGridDB game; its thumbnail is served by this server
    /// (`/api/covers/thumbs/{id}`).
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct CoverOption {
        #[cfg_attr(feature = "ts", ts(type = "number"))]
        pub id: u64,
        pub width: u32,
        pub height: u32,
    }

    /// What the person chose for a game's cover.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase", tag = "kind")]
    pub enum CoverChoice {
        /// A cover from the picker.
        Grid {
            #[cfg_attr(feature = "ts", ts(type = "number"))]
            grid: u64,
        },
        /// No cover: the tile with initials.
        None,
        /// Back to the automatic fetch.
        Automatic,
    }
}
