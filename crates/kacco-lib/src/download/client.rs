//! Shared ordered requests, private metadata delivery and verified file publication.

use std::{
    collections::HashSet,
    future::Future,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use kacco_exec::error::CombinedError;
use reqwest::Response;
use tokio::io::AsyncWriteExt;
use url::Url;

use super::{
    Catalog, CatalogEndpoint, DownloadRequest, DownloadSource, Event, MirrorHttp, MirrorObserver,
    OfficialEndpoints, OutboundRequest, RequestKind,
    http::{finish_attempts, validate_http_url},
    integrity::Verifier,
};

/// HTTP downloader with explicit source order. No source is added implicitly.
/// Dropping a request future cancels it; unfinished temporary files are discarded.
pub struct Downloader {
    http: Arc<MirrorHttp>,
    sources: Vec<Arc<dyn DownloadSource>>,
    options: DownloadOptions,
    official: OfficialEndpoints,
}

impl Downloader {
    pub fn new(
        sources: Vec<Arc<dyn DownloadSource>>,
        options: DownloadOptions,
        user_agent: &str,
    ) -> Result<Self> {
        Self::with_metadata(
            sources,
            options,
            Some(user_agent),
            OfficialEndpoints::default(),
        )
    }

    pub fn with_metadata(
        sources: Vec<Arc<dyn DownloadSource>>,
        options: DownloadOptions,
        user_agent: Option<&str>,
        official: OfficialEndpoints,
    ) -> Result<Self> {
        Self::with_observer(sources, options, user_agent, official, None)
    }

    pub fn with_observer(
        sources: Vec<Arc<dyn DownloadSource>>,
        options: DownloadOptions,
        user_agent: Option<&str>,
        official: OfficialEndpoints,
        observer: Option<MirrorObserver>,
    ) -> Result<Self> {
        let http = Arc::new(MirrorHttp::new(options, user_agent, observer)?);
        Self::with_http(http, sources, options, official)
    }

    pub fn with_http(
        http: Arc<MirrorHttp>,
        sources: Vec<Arc<dyn DownloadSource>>,
        options: DownloadOptions,
        official: OfficialEndpoints,
    ) -> Result<Self> {
        options.validate()?;
        official.validate()?;
        let mut ids = HashSet::new();
        for source in &sources {
            ensure!(
                !source.id().trim().is_empty(),
                "download source ID cannot be empty"
            );
            ensure!(
                ids.insert(source.id()),
                "duplicate download source {:?}",
                source.id()
            );
        }
        Ok(Self {
            http,
            sources,
            options,
            official,
        })
    }

    /// Shared outbound HTTP dispatcher backing this downloader.
    pub fn http(&self) -> &Arc<MirrorHttp> {
        &self.http
    }

    /// Network timeout limits associated with this downloader.
    pub fn options(&self) -> DownloadOptions {
        self.options
    }

    /// Canonical official upstream endpoints associated with this downloader.
    pub fn official(&self) -> &OfficialEndpoints {
        &self.official
    }

    /// Configured download sources in attempt order.
    pub fn sources(&self) -> &[Arc<dyn DownloadSource>] {
        &self.sources
    }

    /// Restores mirror addresses using configured mapping rules. Ambiguous rules
    /// across sources are errors; unknown addresses are preserved without guessing.
    pub fn original_url(&self, url: &Url) -> Result<Url> {
        validate_http_url(url)?;
        let mut original = None;
        for source in &self.sources {
            if let Some(restored) = source.original_url(url).with_context(|| {
                format!(
                    "failed to restore URL using download source {:?}",
                    source.id()
                )
            })? {
                validate_http_url(&restored)?;
                if let Some(existing) = &original {
                    ensure!(existing == &restored, "conflicting original URLs for {url}");
                }
                original = Some(restored);
            }
        }
        Ok(original.unwrap_or_else(|| url.clone()))
    }

    /// Streams to a temporary file next to the destination, verifies all declared
    /// expectations, then publishes without replacing an existing file. Parent
    /// directories must exist. Local I/O failures stop immediately rather than
    /// requesting the file again from another website.
    pub async fn download_to(
        &self,
        request: &DownloadRequest,
        destination: &Path,
    ) -> Result<DownloadOutcome> {
        self.download_to_with_progress(request, destination, &|_| Ok(()))
            .await
    }

    /// Downloads through the same publication path while reporting per-attempt byte counts.
    pub async fn download_to_with_progress(
        &self,
        request: &DownloadRequest,
        destination: &Path,
        progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
    ) -> Result<DownloadOutcome> {
        self.download_to_with_options(request, destination, false, progress)
            .await
    }

    /// Downloads through the verified staging path, optionally replacing an existing regular file
    /// only after full size and checksum verification succeeds.
    pub async fn download_to_with_options(
        &self,
        request: &DownloadRequest,
        destination: &Path,
        overwrite: bool,
        progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
    ) -> Result<DownloadOutcome> {
        if destination.file_name().is_none() {
            return Err(LocalDownloadError::new("download destination must name a file").into());
        }
        match tokio::fs::symlink_metadata(destination).await {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(LocalDownloadError::with_source(
                    format!("failed to inspect download destination {destination:?}"),
                    error.into(),
                )
                .into());
            }
            Ok(metadata) => {
                if !overwrite {
                    return Err(LocalDownloadError::new(format!(
                        "download destination already exists: {destination:?}"
                    ))
                    .into());
                }
                if metadata.is_dir() {
                    return Err(LocalDownloadError::new(format!(
                        "download destination is a directory: {destination:?}"
                    ))
                    .into());
                }
            }
        }
        let parent = destination
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let (staged, size, url) = self
            .try_urls(
                request.url(),
                RequestKind::File,
                progress,
                |source, url| async move {
                    let temporary = tempfile::NamedTempFile::new_in(parent).map_err(|error| {
                        AttemptError::Local(
                            LocalDownloadError::with_source(
                                "failed to create temporary download file",
                                error.into(),
                            )
                            .into(),
                        )
                    })?;
                    let (file, staged) = temporary.into_parts();
                    let mut file = tokio::fs::File::from_std(file);
                    let mut response = self
                        .response(source.as_ref(), &url)
                        .await
                        .map_err(AttemptError::Remote)?;
                    let url = response.url().clone();
                    let total = request.size().or_else(|| response.content_length());
                    progress(Event::Bytes { received: 0, total }).map_err(|error| {
                        AttemptError::Local(
                            LocalDownloadError::with_source(
                                "download progress observer failed",
                                error,
                            )
                            .into(),
                        )
                    })?;
                    let mut verifier = Verifier::new(request);
                    while let Some(chunk) = response
                        .chunk()
                        .await
                        .context("failed to read download response")
                        .map_err(AttemptError::Remote)?
                    {
                        verifier.update(&chunk).map_err(AttemptError::Remote)?;
                        file.write_all(&chunk).await.map_err(|error| {
                            AttemptError::Local(
                                LocalDownloadError::with_source(
                                    "failed to write temporary download file",
                                    error.into(),
                                )
                                .into(),
                            )
                        })?;
                        progress(Event::Bytes {
                            received: verifier.received(),
                            total,
                        })
                        .map_err(|error| {
                            AttemptError::Local(
                                LocalDownloadError::with_source(
                                    "download progress observer failed",
                                    error,
                                )
                                .into(),
                            )
                        })?;
                    }
                    progress(Event::Verifying).map_err(|error| {
                        AttemptError::Local(
                            LocalDownloadError::with_source(
                                "download progress observer failed",
                                error,
                            )
                            .into(),
                        )
                    })?;
                    let size = verifier.finish().map_err(AttemptError::Remote)?;
                    file.flush().await.map_err(|error| {
                        AttemptError::Local(
                            LocalDownloadError::with_source(
                                "failed to flush temporary download file",
                                error.into(),
                            )
                            .into(),
                        )
                    })?;
                    drop(file);
                    Ok((staged, size, url))
                },
            )
            .await?;
        let publish = if overwrite {
            staged.persist(destination)
        } else {
            staged.persist_noclobber(destination)
        };
        publish.map_err(|error| {
            LocalDownloadError::with_source(
                format!("failed to publish download to {destination:?}"),
                error.error.into(),
            )
        })?;
        progress(Event::Completed {
            kind: RequestKind::File,
        })
        .map_err(|error| {
            LocalDownloadError::with_source("download progress observer failed", error)
        })?;
        Ok(DownloadOutcome {
            destination: destination.to_owned(),
            url,
            size,
        })
    }

    /// Only target wrappers receive response bytes. Decoding and semantic checks
    /// happen within each attempt, so malformed metadata can fall back too.
    pub(super) async fn metadata<T>(
        &self,
        url: &Url,
        decode: impl Fn(&[u8]) -> Result<T>,
    ) -> Result<T> {
        self.metadata_with_progress(url, decode, &|_| Ok(())).await
    }

    pub(super) async fn metadata_with_progress<T>(
        &self,
        url: &Url,
        decode: impl Fn(&[u8]) -> Result<T>,
        progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
    ) -> Result<T> {
        let decode = &decode;
        let value = self
            .try_urls(
                url,
                RequestKind::Metadata,
                progress,
                |source, url| async move {
                    let bytes = self
                        .fetch_bytes(source.as_ref(), &url)
                        .await
                        .map_err(AttemptError::Remote)?;
                    decode(&bytes)
                        .context("invalid download metadata")
                        .map_err(AttemptError::Remote)
                },
            )
            .await?;
        progress(Event::Completed {
            kind: RequestKind::Metadata,
        })?;
        Ok(value)
    }

    /// Queries a version catalog across configured sources without emitting progress events.
    pub(super) async fn query_catalog<T, R>(
        &self,
        official: CatalogEndpoint<T>,
        override_for: impl Fn(&dyn Catalog) -> Result<Option<CatalogEndpoint<T>>>,
        select: impl Fn(T) -> Result<R>,
    ) -> Result<R> {
        self.query_catalog_with_progress(official, override_for, select, &|_| Ok(()))
            .await
    }

    /// Queries a version catalog across configured sources, allowing mirror-specific
    /// catalog overrides and per-attempt selection so lagging mirrors can fall back.
    pub(super) async fn query_catalog_with_progress<T, R>(
        &self,
        official: CatalogEndpoint<T>,
        override_for: impl Fn(&dyn Catalog) -> Result<Option<CatalogEndpoint<T>>>,
        select: impl Fn(T) -> Result<R>,
        progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
    ) -> Result<R> {
        validate_http_url(&official.url)?;
        let mut seen = HashSet::new();
        let mut errors = Vec::new();
        for source in &self.sources {
            let candidates = if let Some(catalog) = source.catalog()
                && let Some(custom) = override_for(catalog).with_context(|| {
                    format!(
                        "failed to resolve catalog endpoint for download source {:?}",
                        source.id()
                    )
                })? {
                vec![custom]
            } else {
                source
                    .translate(&official.url)
                    .with_context(|| {
                        format!(
                            "failed to translate {} using download source {:?}",
                            official.url,
                            source.id()
                        )
                    })?
                    .into_iter()
                    .map(|url| CatalogEndpoint {
                        url,
                        decode: official.decode,
                    })
                    .collect()
            };
            for endpoint in candidates {
                validate_http_url(&endpoint.url)?;
                if !seen.insert(endpoint.url.clone()) {
                    continue;
                }
                progress(Event::AttemptStarted {
                    kind: RequestKind::Metadata,
                    source: source.id(),
                })?;
                let attempt = match self.fetch_bytes(source.as_ref(), &endpoint.url).await {
                    Ok(bytes) => (endpoint.decode)(&bytes)
                        .context("invalid download metadata")
                        .and_then(&select),
                    Err(error) => Err(error),
                };
                match attempt {
                    Ok(value) => {
                        progress(Event::Completed {
                            kind: RequestKind::Metadata,
                        })?;
                        return Ok(value);
                    }
                    Err(error) => {
                        let error = error.context(format!(
                            "download source {:?} failed for {}",
                            source.id(),
                            endpoint.url
                        ));
                        if let Err(observer) = progress(Event::AttemptFailed {
                            kind: RequestKind::Metadata,
                            source: source.id(),
                        }) {
                            return Err(CombinedError::new(error, observer).into());
                        }
                        errors.push(error);
                    }
                }
            }
        }
        Err(finish_attempts(
            &official.url,
            errors,
            "failed to download",
        ))
    }

    async fn fetch_bytes(&self, source: &dyn DownloadSource, url: &Url) -> Result<Bytes> {
        self.response(source, url)
            .await?
            .bytes()
            .await
            .context("failed to read download metadata")
    }

    async fn response(&self, source: &dyn DownloadSource, url: &Url) -> Result<Response> {
        let response = self
            .http
            .send(source, OutboundRequest::get(url))
            .await
            .context("download HTTP request failed")?
            .error_for_status()
            .context("download HTTP status error")?;
        ensure!(
            response.status().is_success(),
            "unexpected download HTTP status {}",
            response.status()
        );
        Ok(response)
    }

    async fn try_urls<T, F, Fut>(
        &self,
        original: &Url,
        kind: RequestKind,
        progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
        mut attempt: F,
    ) -> Result<T>
    where
        F: FnMut(Arc<dyn DownloadSource>, Url) -> Fut,
        Fut: Future<Output = std::result::Result<T, AttemptError>>,
    {
        let original = self.original_url(original)?;
        let mut seen = HashSet::new();
        let mut errors = Vec::new();
        for source in &self.sources {
            let urls = source.translate(&original).with_context(|| {
                format!(
                    "failed to translate {original} using download source {:?}",
                    source.id()
                )
            })?;
            for url in urls {
                validate_http_url(&url)?;
                if !seen.insert(url.clone()) {
                    continue;
                }
                progress(Event::AttemptStarted {
                    kind,
                    source: source.id(),
                })
                .map_err(|error| {
                    LocalDownloadError::with_source("download progress observer failed", error)
                })?;
                match attempt(Arc::clone(source), url.clone()).await {
                    Ok(value) => return Ok(value),
                    Err(AttemptError::Local(error)) => return Err(error),
                    Err(AttemptError::Remote(error)) => {
                        let error = error.context(format!(
                            "download source {:?} failed for {url}",
                            source.id()
                        ));
                        if let Err(observer) = progress(Event::AttemptFailed {
                            kind,
                            source: source.id(),
                        }) {
                            let observer = LocalDownloadError::with_source(
                                "download progress observer failed",
                                observer,
                            )
                            .into();
                            return Err(CombinedError::new(error, observer).into());
                        }
                        errors.push(error);
                    }
                }
            }
        }
        Err(finish_attempts(&original, errors, "failed to download"))
    }
}

/// Network limits shared by metadata and file requests. Timeouts apply to
/// connection establishment and each response read, not the total file duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownloadOptions {
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
}

impl DownloadOptions {
    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            !self.connect_timeout.is_zero(),
            "download connect timeout must be positive"
        );
        ensure!(
            !self.read_timeout.is_zero(),
            "download read timeout must be positive"
        );
        Ok(())
    }
}

impl Default for DownloadOptions {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(10),
            read_timeout: Duration::from_secs(30),
        }
    }
}

/// A verified and published file; `url` is the final HTTP address after redirects.
#[derive(Debug, Clone)]
pub struct DownloadOutcome {
    pub destination: PathBuf,
    pub url: Url,
    pub size: u64,
}

/// Local destination, filesystem, or progress-observer failure that must not trigger remote fallback.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct LocalDownloadError {
    message: String,
    #[source]
    source: Option<anyhow::Error>,
}

impl LocalDownloadError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            source: None,
        }
    }

    fn with_source(message: impl Into<String>, source: anyhow::Error) -> Self {
        Self {
            message: message.into(),
            source: Some(source),
        }
    }
}

enum AttemptError {
    Remote(anyhow::Error),
    Local(anyhow::Error),
}
