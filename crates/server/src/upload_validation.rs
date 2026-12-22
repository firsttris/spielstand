//! Validate while the upload is still temporary, before any publication effects.

use crate::{
    app::AppState,
    blobs::Received,
    error::{ApiResult, AppError},
};
use spielstand_core::pack::PackError;
use spielstand_protocol::VersionMeta;

pub(crate) async fn validate(
    state: &AppState,
    meta: &VersionMeta,
    received: Received,
) -> ApiResult<Received> {
    let permit = state.upload_validation.clone().acquire_owned().await?;
    let files = meta.files.clone();
    let limit = state.settings.max_unpacked;
    tokio::task::spawn_blocking(move || {
        // Own the permit and temporary file until blocking work ends, even if the request
        // is cancelled. Dropping its async future does not stop a decoder already running.
        let _permit = permit;
        spielstand_core::pack::validate(&received.tmp, &files, limit)?;
        Ok::<_, PackError>(received)
    })
    .await?
    .map_err(refusal)
}

/// The package is refused, unless this server could not read it. Damaged data is an I/O error to
/// the decoders as well, but not one the system has a number for; that one can lie below the
/// decoders' own.
fn refusal(e: PackError) -> AppError {
    let e = anyhow::Error::new(e);
    let from_the_system = e
        .chain()
        .filter_map(|e| e.downcast_ref::<std::io::Error>())
        .any(|e| e.raw_os_error().is_some());
    match from_the_system {
        true => AppError::Internal(e.context("reading an upload")),
        false => AppError::BadRequest(format!("package: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;
    use spielstand_core::pack::{self, Source};
    use spielstand_protocol::Trigger;
    use std::{sync::Arc, time::Duration};

    /// Damaged data and a disk that fails both come as I/O errors from the decoder.
    #[tokio::test]
    async fn a_damaged_package_is_refused_and_an_unreadable_one_is_the_servers_trouble() {
        let dir = tempfile::tempdir().unwrap();
        let blob = dir.path().join("package");
        let input = dir.path().join("save");
        std::fs::write(&input, vec![7; 100_000]).unwrap();
        let source = Source {
            path: input,
            portable: "<home>/save".into(),
        };
        let packed = pack::pack(&[source], &blob).unwrap();
        let check = || spielstand_core::pack::validate(&blob, &packed.files, u64::MAX).map_err(refusal);
        assert!(check().is_ok());
        let whole = std::fs::read(&blob).unwrap();
        for damaged in [&whole[..whole.len() / 2], b"no archive at all", b""] {
            std::fs::write(&blob, damaged).unwrap();
            assert!(matches!(check(), Err(AppError::BadRequest(_))));
        }
        std::fs::remove_file(&blob).unwrap();
        assert!(matches!(check(), Err(AppError::Internal(_))));
        std::fs::create_dir(&blob).unwrap();
        assert!(matches!(check(), Err(AppError::Internal(_))));
    }

    #[tokio::test]
    async fn validation_waits_for_a_slot_and_releases_it_after_rejection() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::open(Settings::for_tests(dir.path().join("server")))
            .await
            .unwrap();
        let input = dir.path().join("save");
        std::fs::write(&input, "hello").unwrap();
        let blob = tempfile::NamedTempFile::new_in(dir.path())
            .unwrap()
            .into_temp_path();
        let packed = pack::pack(
            &[Source {
                path: input,
                portable: "<home>/save".into(),
            }],
            &blob,
        )
        .unwrap();
        let meta = VersionMeta {
            id: "test".into(),
            game: "G".into(),
            parent: None,
            device: "test".into(),
            created_at: chrono::Utc::now(),
            trigger: Trigger::Manual,
            session_seconds: None,
            content_hash: packed.content_hash,
            blob_sha256: packed.blob_sha256.clone(),
            blob_size: packed.blob_size,
            files: vec![],
            prefix: None,
            title: None,
            merged_from: None,
        };
        let received = Received {
            tmp: blob,
            sha256: packed.blob_sha256,
            size: packed.blob_size,
        };
        let permits = Arc::clone(&state.upload_validation)
            .acquire_many_owned(2)
            .await
            .unwrap();
        let (started, ready) = tokio::sync::oneshot::channel();
        let task_state = state.clone();
        let mut task = tokio::spawn(async move {
            started.send(()).unwrap();
            validate(&task_state, &meta, received).await
        });
        ready.await.unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(20), &mut task)
                .await
                .is_err()
        );
        drop(permits);
        assert!(matches!(task.await.unwrap(), Err(AppError::BadRequest(_))));
        assert_eq!(state.upload_validation.available_permits(), 2);
    }
}
