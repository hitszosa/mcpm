//! Sole authlib-injector download API: catalog queries, validation and fixed releases.
//!
//! Raw protocol fields stay private in catalog implementations. A resolved release
//! preserves the same build and SHA-256 across download-source fallback; downloading
//! does not query latest again.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use url::Url;

use super::{
    CatalogEndpoint, Checksum, ChecksumAlgorithm, DownloadOutcome, DownloadRequest, Downloader,
    Event, OfficialEndpoints,
    catalog::AuthlibBuildInfo,
};

/// Canonical upstream endpoint and single decoder for authlib-injector's latest release JSON.
pub(crate) fn official_latest_endpoint(
    endpoints: &OfficialEndpoints,
) -> Result<CatalogEndpoint<AuthlibBuildInfo>> {
    Ok(CatalogEndpoint {
        url: Url::parse(&endpoints.authlib_latest)?,
        decode: decode_authlib_build,
    })
}

/// Canonical upstream endpoint and single decoder for a specific authlib-injector build JSON.
pub(crate) fn official_build_endpoint(
    endpoints: &OfficialEndpoints,
    build: u64,
) -> Result<CatalogEndpoint<AuthlibBuildInfo>> {
    let mut root = endpoints.authlib_artifact_root.clone();
    if !root.ends_with('/') {
        root.push('/');
    }
    Ok(CatalogEndpoint {
        url: Url::parse(&root)?.join(&format!("{build}.json"))?,
        decode: decode_authlib_build,
    })
}

/// Resolves the latest build reported by the first successful configured source.
/// A mirror may lag behind upstream; this does not merge version catalogs.
pub async fn latest(downloader: &Downloader) -> Result<Release> {
    latest_with_progress(downloader, &|_| Ok(())).await
}

/// Resolves latest through the configured catalog and reports request source changes.
pub async fn latest_with_progress(
    downloader: &Downloader,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<Release> {
    let official = official_latest_endpoint(downloader.official())?;
    downloader
        .query_catalog_with_progress(
            official,
            |catalog| catalog.authlib_latest(),
            |info| Release::from_catalog(info, downloader),
            progress,
        )
        .await
}

/// Resolves one exact build. A response for a different build is rejected within
/// the request attempt so another configured source can be tried.
pub async fn build(downloader: &Downloader, build_number: u64) -> Result<Release> {
    let official = official_build_endpoint(downloader.official(), build_number)?;
    downloader
        .query_catalog(
            official,
            |catalog| catalog.authlib_build(build_number),
            |info| {
                let release = Release::from_catalog(info, downloader)?;
                ensure!(
                    release.build_number == build_number,
                    "authlib-injector returned build {} instead of {build_number}",
                    release.build_number
                );
                Ok(release)
            },
        )
        .await
}

/// A fixed upstream build with validated download expectations.
/// Its private protocol representation cannot be accessed or independently decoded.
#[derive(Debug, Clone)]
pub struct Release {
    build_number: u64,
    version: String,
    release_time: Option<String>,
    request: DownloadRequest,
}

impl Release {
    pub fn build_number(&self) -> u64 {
        self.build_number
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    pub fn release_time(&self) -> Option<&str> {
        self.release_time.as_deref()
    }

    pub fn sha256(&self) -> &str {
        self.request.checksums()[0].value()
    }

    /// Downloads and verifies this build to an absent destination. No Java
    /// process is executed and no server configuration is changed.
    pub async fn download_to(
        &self,
        downloader: &Downloader,
        destination: &Path,
    ) -> Result<DownloadOutcome> {
        self.download_to_with_progress(downloader, destination, &|_| Ok(()))
            .await
    }

    /// Reports file transfer progress without reselecting the fixed release on fallback.
    pub async fn download_to_with_progress(
        &self,
        downloader: &Downloader,
        destination: &Path,
        progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
    ) -> Result<DownloadOutcome> {
        downloader
            .download_to_with_progress(&self.request, destination, progress)
            .await
            .with_context(|| {
                format!(
                    "failed to download authlib-injector build {}",
                    self.build_number
                )
            })
    }

    fn from_catalog(info: AuthlibBuildInfo, downloader: &Downloader) -> Result<Self> {
        ensure!(
            !info.version.trim().is_empty(),
            "authlib-injector version is empty"
        );
        let checksum = Checksum::new(ChecksumAlgorithm::Sha256, &info.sha256)
            .context("invalid authlib-injector SHA-256")?;
        let url = downloader.original_url(&info.download_url)?;
        Ok(Self {
            build_number: info.build_number,
            version: info.version,
            release_time: info.release_time,
            request: DownloadRequest::new(url, None, vec![checksum])?,
        })
    }
}

fn decode_authlib_build(bytes: &[u8]) -> Result<AuthlibBuildInfo> {
    let metadata: AuthlibMetadata =
        serde_json::from_slice(bytes).context("invalid authlib-injector release JSON")?;
    Ok(AuthlibBuildInfo {
        build_number: metadata.build_number,
        version: metadata.version,
        release_time: metadata.release_time,
        download_url: metadata.download_url,
        sha256: metadata.checksums.sha256,
    })
}

#[derive(Deserialize)]
struct AuthlibMetadata {
    build_number: u64,
    version: String,
    #[serde(default)]
    release_time: Option<String>,
    download_url: Url,
    checksums: AuthlibChecksums,
}

#[derive(Deserialize)]
struct AuthlibChecksums {
    sha256: String,
}
