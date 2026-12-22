//! What an upload says about its version besides what the version is. Not for the web UI.

use serde::{Deserialize, Serialize};

use crate::VersionMeta;

/// The JSON an upload begins with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadManifest {
    #[serde(flatten)]
    pub meta: VersionMeta,
    /// The PC left this state for a version a person chose, before it could send it: it is kept,
    /// but neither becomes the current state nor a second one to choose from. A server that does
    /// not know this places it like any other.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub set_aside: bool,
}

impl From<&VersionMeta> for UploadManifest {
    fn from(meta: &VersionMeta) -> Self {
        Self {
            meta: meta.clone(),
            set_aside: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Older agents send, and older servers read, only the version.
    #[test]
    fn a_manifest_is_the_version_with_one_more_field() {
        let version = serde_json::json!({
            "id": "1", "game": "G", "parent": null, "device": "d", "createdAt": "2026-01-01T00:00:00Z",
            "trigger": "session", "sessionSeconds": 60, "contentHash": "c", "blobSha256": "b",
            "blobSize": 1, "files": []
        });
        let mut manifest: UploadManifest = serde_json::from_value(version.clone()).unwrap();
        assert!(!manifest.set_aside);
        assert_eq!(serde_json::to_value(&manifest).unwrap(), version);
        manifest.set_aside = true;
        let sent = serde_json::to_value(&manifest).unwrap();
        assert_eq!(sent["setAside"], true);
        assert_eq!(
            serde_json::from_value::<VersionMeta>(sent).unwrap(),
            manifest.meta
        );
    }
}
