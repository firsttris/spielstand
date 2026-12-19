//! What the conflict chooser shows to answer "which state is further along": the common
//! ancestor, the play time on each side since then, and the files that differ.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

shared! {
    /// A conflict between the head and the open branches, compared from their common ancestor.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ConflictView {
        /// The nearest state every side grew from; `None` when it is not known (removed by
        /// retention, imported history, or a PC's first state, which has no parent).
        pub ancestor: Option<Ancestor>,
        /// The head first, then the open branches, oldest first.
        pub sides: Vec<ConflictSide>,
        /// Files that differ between the sides or from the ancestor, by path.
        pub files: Vec<ConflictFile>,
        /// "Keep both" is possible: two sides, a known ancestor, each side changed something and
        /// no file clashes.
        pub can_keep_both: bool,
    }

    /// Keep both sides of the conflict the web UI showed in one new version.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct KeepBothRequest {
        pub seen: crate::SeenState,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Ancestor {
        pub id: String,
        pub device_name: String,
        pub created_at: DateTime<Utc>,
    }

    /// One state to choose from, measured from the common ancestor.
    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ConflictSide {
        pub version: String,
        /// Play time of the sessions on this side since the ancestor; `None` without an ancestor.
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        pub played_seconds: Option<u64>,
        /// Versions on this side since the ancestor, this one included; `None` without an ancestor.
        pub versions_since: Option<u32>,
    }

    /// How a file of one side compares to the ancestor.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub enum FileChange {
        Unchanged,
        Changed,
        Added,
        Removed,
        /// Neither the ancestor nor this side has the file.
        Absent,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct SideFile {
        /// `None` when this side does not have the file.
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        pub size: Option<u64>,
        /// `None` when the ancestor is not known.
        pub change: Option<FileChange>,
    }

    #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct ConflictFile {
        pub path: String,
        #[cfg_attr(feature = "ts", ts(type = "number | null"))]
        pub ancestor_size: Option<u64>,
        /// In the order of [`ConflictView::sides`].
        pub sides: Vec<SideFile>,
        /// Every side holds the same content (both made the same change).
        pub sides_agree: bool,
        /// More than one side changed the file, each differently: only one of them can be kept.
        pub clash: bool,
    }
}
