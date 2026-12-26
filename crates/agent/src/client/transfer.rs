//! Packages on their way. A save can be large and a line slow, so nothing limits how long a
//! transfer takes as a whole, only how long it may stand still: a server that went silent is
//! given up after a minute or two, a slow one never.

use std::{
    fmt,
    future::Future,
    path::Path,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use futures::{Stream, StreamExt};
use spielstand_protocol::{UploadManifest, UploadOutcome, paths};
use tokio::io::AsyncWriteExt;

use super::{Client, framed_prefix, ok};

/// How long a transfer may stand still.
#[derive(Clone, Copy, Debug)]
pub struct Patience {
    /// Without a byte arriving.
    pub idle: Duration,
    /// Without a byte taken. Longer: a slow line first empties what the system holds ready for it.
    pub sending: Duration,
    /// After the last byte of an upload: the server checks the whole package before it answers.
    pub answer: Duration,
}

impl Default for Patience {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(60),
            sending: Duration::from_secs(120),
            answer: Duration::from_secs(600),
        }
    }
}

/// The transfer stood still for too long.
#[derive(Debug)]
pub struct StoodStill;

impl fmt::Display for StoodStill {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the server went silent during a transfer")
    }
}

impl std::error::Error for StoodStill {}

/// When an upload last moved, and how long it may stand still from then on.
#[derive(Clone)]
struct Progress(Arc<Mutex<(Instant, Duration)>>);

impl Progress {
    fn new(patience: Duration) -> Self {
        Self(Arc::new(Mutex::new((Instant::now(), patience))))
    }

    fn moved(&self, patience: Duration) {
        *self.0.lock().unwrap() = (Instant::now(), patience);
    }

    /// Ends once nothing moved for too long.
    async fn stands_still(&self) {
        loop {
            let (at, patience) = *self.0.lock().unwrap();
            let left = patience.saturating_sub(at.elapsed());
            if left.is_zero() {
                return;
            }
            tokio::time::sleep(left).await;
        }
    }
}

/// `body`, noting in `progress` whenever a part of it is taken, and its end.
fn watched<S: Stream>(body: S, progress: Progress, patience: Patience) -> impl Stream<Item = S::Item> {
    let end = progress.clone();
    body.inspect(move |_| progress.moved(patience.sending))
        .chain(futures::stream::poll_fn(move |_| {
            end.moved(patience.answer);
            std::task::Poll::Ready(None)
        }))
}

async fn within<T, E>(patience: Duration, step: impl Future<Output = Result<T, E>>) -> anyhow::Result<T>
where
    anyhow::Error: From<E>,
{
    match tokio::time::timeout(patience, step).await {
        Ok(done) => Ok(done?),
        Err(_) => Err(StoodStill.into()),
    }
}

impl Client {
    /// Sends a version with its package; given only the version, it is this PC's state.
    pub async fn upload(
        &self,
        manifest: impl Into<UploadManifest>,
        blob: &Path,
    ) -> anyhow::Result<UploadOutcome> {
        let prefix = framed_prefix(&manifest.into())?;
        let file = tokio::fs::File::open(blob).await?;
        let body = futures::stream::once(async move { Ok::<_, std::io::Error>(bytes::Bytes::from(prefix)) })
            .chain(tokio_util::io::ReaderStream::new(file));
        let progress = Progress::new(self.patience.sending);
        let request = self
            .http
            .post(self.url(paths::VERSIONS))
            .bearer_auth(&self.token)
            .body(reqwest::Body::wrap_stream(watched(
                body,
                progress.clone(),
                self.patience,
            )));
        tokio::select! {
            answer = async { anyhow::Ok(ok(request.send().await?).await?.json().await?) } => answer,
            () = progress.stands_still() => Err(StoodStill.into()),
        }
    }

    /// Downloads a package to `target` (written to a temporary name first).
    pub async fn download(&self, id: &str, target: &Path) -> anyhow::Result<()> {
        let request = self
            .http
            .get(self.url(&paths::version_blob(id)))
            .bearer_auth(&self.token);
        if let Some(dir) = target.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        let tmp = target.with_extension("partial");
        let received = self.receive(request, &tmp).await;
        if received.is_err() {
            let _ = tokio::fs::remove_file(&tmp).await;
        }
        received?;
        tokio::fs::rename(&tmp, target).await?;
        Ok(())
    }

    async fn receive(&self, request: reqwest::RequestBuilder, to: &Path) -> anyhow::Result<()> {
        let answer = within(self.patience.idle, async { ok(request.send().await?).await }).await?;
        let mut file = tokio::fs::File::create(to).await?;
        let mut stream = answer.bytes_stream();
        while let Some(chunk) = within(self.patience.idle, async { stream.next().await.transpose() }).await? {
            file.write_all(&chunk).await?;
        }
        // The last write may still be under way; `sync_all` waits for it, but keeps its error.
        file.flush().await?;
        file.sync_all().await?;
        Ok(())
    }

    /// The agent of the server's version for this machine, as released; with `.sig` as `what` its
    /// signature.
    pub async fn release(&self, what: &str) -> anyhow::Result<Vec<u8>> {
        let system = if cfg!(windows) { "-windows" } else { "" };
        let path = format!("/download/release/{}{system}{what}", std::env::consts::ARCH);
        let request = self.http.get(self.url(&path));
        let answer = within(self.patience.idle, async { ok(request.send().await?).await }).await?;
        let mut stream = answer.bytes_stream();
        let mut binary = vec![];
        while let Some(chunk) = within(self.patience.idle, async { stream.next().await.transpose() }).await? {
            binary.extend_from_slice(&chunk);
        }
        Ok(binary)
    }
}
