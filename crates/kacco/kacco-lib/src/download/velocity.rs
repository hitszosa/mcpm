//! PaperMC Fill v3 Velocity proxy release resolution and SHA-256-verified downloads.
//!
//! Resolves `projects/velocity` builds through PaperMC Fill v3 (or configured mirror/catalog
//! overrides), fixes the exact Velocity version, build number, official artifact URL, and
//! SHA-256 digest into a [`VelocityRelease`], and downloads through [`Downloader`].

use std::{
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use url::Url;

use super::{
    CatalogEndpoint, Checksum, ChecksumAlgorithm, DownloadOutcome, DownloadRequest, Downloader,
    Event, OfficialEndpoints,
    catalog::{CoreBuildEntry, CoreVersionList},
    core::{
        MAX_LATEST_PROBE_VERSIONS, is_safe_core_filename,
        papermc::{
            STABLE_CHANNEL_RANK, build_download_request, channel_rank,
            official_fill_builds_endpoint, official_fill_versions_endpoint, select_build,
        },
        parse_build_number,
    },
    is_valid_segment,
};
use crate::local::codec::Codec;

const VELOCITY_PROJECT_ID: &str = "velocity";
const VELOCITY_PROJECT_NAME: &str = "Velocity";

/// Fixed, SHA-256-verified Velocity proxy release artifact.
///
/// Once resolved, downloading across mirror fallbacks always fetches the same official
/// artifact URL and verifies the same SHA-256 digest without querying upstream catalogs again.
#[derive(Debug, Clone)]
pub struct VelocityRelease {
    velocity_version: String,
    build: String,
    channel: Option<String>,
    filename: String,
    request: DownloadRequest,
}

impl VelocityRelease {
    fn new(
        velocity_version: String,
        build: String,
        channel: Option<String>,
        filename: String,
        request: DownloadRequest,
    ) -> Result<Self> {
        ensure!(
            !velocity_version.is_empty() && is_valid_segment(&velocity_version),
            "invalid Velocity version: {velocity_version:?}"
        );
        ensure!(
            !build.is_empty() && is_valid_segment(&build),
            "invalid Velocity build identifier: {build:?}"
        );
        ensure!(
            is_safe_core_filename(&filename),
            "invalid Velocity download filename: {filename:?}"
        );
        ensure!(
            !request.checksums().is_empty()
                && request
                    .checksums()
                    .iter()
                    .all(|checksum| checksum.algorithm() == ChecksumAlgorithm::Sha256),
            "Velocity release must declare a SHA-256 checksum"
        );
        Ok(Self {
            velocity_version,
            build,
            channel,
            filename,
            request,
        })
    }

    pub fn velocity_version(&self) -> &str {
        &self.velocity_version
    }

    pub fn build(&self) -> &str {
        &self.build
    }

    pub fn channel(&self) -> Option<&str> {
        self.channel.as_deref()
    }

    pub fn filename(&self) -> &str {
        &self.filename
    }

    pub fn download_url(&self) -> &Url {
        self.request.url()
    }

    pub fn size(&self) -> Option<u64> {
        self.request.size()
    }

    pub fn checksum(&self) -> &Checksum {
        &self.request.checksums()[0]
    }

    pub fn request(&self) -> &DownloadRequest {
        &self.request
    }

    /// Downloads and verifies this Velocity JAR to an absent destination.
    pub async fn download_to(
        &self,
        downloader: &Downloader,
        destination: &Path,
    ) -> Result<DownloadOutcome> {
        self.download_to_with_progress(downloader, destination, &|_| Ok(()))
            .await
    }

    /// Downloads the fixed Velocity JAR while reporting transfer progress.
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
                    "failed to download Velocity {} (build {})",
                    self.velocity_version, self.build
                )
            })
    }
}

/// Sole transport codec for an already resolved Velocity artifact, preserving the exact SHA-256.
impl Codec for VelocityRelease {
    fn encode(&self) -> Result<Vec<u8>> {
        let checksum = self.checksum();
        Ok(serde_json::to_vec(&ResolvedVelocityWire {
            velocity_version: self.velocity_version.clone(),
            build: self.build.clone(),
            channel: self.channel.clone(),
            filename: self.filename.clone(),
            url: self.request.url().clone(),
            size: self.request.size(),
            sha256: checksum.value().to_owned(),
        })?)
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let wire: ResolvedVelocityWire =
            serde_json::from_slice(bytes).context("invalid resolved Velocity artifact")?;
        let checksum = Checksum::new(ChecksumAlgorithm::Sha256, &wire.sha256)?;
        let request = DownloadRequest::new(wire.url, wire.size, vec![checksum])?;
        Self::new(
            wire.velocity_version,
            wire.build,
            wire.channel,
            wire.filename,
            request,
        )
    }
}

/// Canonical upstream endpoint and single decoder for PaperMC Fill v3 Velocity project versions.
pub(crate) fn official_versions_endpoint(
    endpoints: &OfficialEndpoints,
) -> Result<CatalogEndpoint<CoreVersionList>> {
    official_fill_versions_endpoint(endpoints, VELOCITY_PROJECT_ID)
}

/// Canonical upstream endpoint and single decoder for a PaperMC Fill v3 Velocity version's builds.
pub(crate) fn official_builds_endpoint(
    endpoints: &OfficialEndpoints,
    version: &str,
) -> Result<CatalogEndpoint<Vec<CoreBuildEntry>>> {
    official_fill_builds_endpoint(endpoints, VELOCITY_PROJECT_ID, version, "Velocity version")
}

/// Resolves a Velocity release without emitting progress events.
///
/// - `requested_version`: `None` or `Some("latest")` picks the newest non-hyphenated release
///   (e.g. `4.3.1`, skipping `4.3.2-SNAPSHOT`); `Some("latest-snapshot")` walks newest-first
///   including `-SNAPSHOT` versions; any other value selects that exact Velocity version.
/// - `requested_build`: `None` or `Some("latest")` picks the highest build of the highest channel
///   rank; an integer string selects that exact build number.
pub async fn resolve(
    downloader: &Downloader,
    requested_version: Option<&str>,
    requested_build: Option<&str>,
) -> Result<VelocityRelease> {
    resolve_with_progress(downloader, requested_version, requested_build, &|_| Ok(())).await
}

/// Resolves a Velocity release while reporting catalog lookup progress events.
pub async fn resolve_with_progress(
    downloader: &Downloader,
    requested_version: Option<&str>,
    requested_build: Option<&str>,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<VelocityRelease> {
    let version = parse_requested_version(requested_version)?;
    let build = parse_requested_build(requested_build)?;

    resolve_inner(downloader, version, build, progress)
        .await
        .with_context(|| match (requested_version, requested_build) {
            (Some(version), Some(build)) => {
                format!("failed to resolve Velocity {version} (build {build})")
            }
            (Some(version), None) => format!("failed to resolve Velocity {version}"),
            (None, Some(build)) => format!("failed to resolve Velocity build {build}"),
            (None, None) => "failed to resolve latest Velocity".to_owned(),
        })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RequestedVersion<'a> {
    Latest,
    LatestSnapshot,
    Exact(&'a str),
}

async fn resolve_inner(
    downloader: &Downloader,
    requested_version: RequestedVersion<'_>,
    requested_build: Option<u64>,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<VelocityRelease> {
    match (requested_version, requested_build) {
        (RequestedVersion::Latest, None) => {
            let versions_ep = official_versions_endpoint(downloader.official())?;
            let candidates = downloader
                .query_catalog_with_progress(
                    versions_ep,
                    |catalog| catalog.velocity_versions(),
                    |list| candidate_versions(&list, false),
                    progress,
                )
                .await?;
            let mut best_fallback: Option<(u8, String, CoreBuildEntry)> = None;
            let mut first_error = None;
            for version in candidates.into_iter().take(MAX_LATEST_PROBE_VERSIONS) {
                let builds_ep = official_builds_endpoint(downloader.official(), &version)?;
                let observer_failed = AtomicBool::new(false);
                let observed_progress = |event: Event<'_>| {
                    let result = progress(event);
                    if result.is_err() {
                        observer_failed.store(true, Ordering::Relaxed);
                    }
                    result
                };
                let outcome = downloader
                    .query_catalog_with_progress(
                        builds_ep,
                        |catalog| catalog.velocity_builds(&version),
                        |entries| {
                            select_build(
                                entries,
                                VELOCITY_PROJECT_NAME,
                                &format!("Velocity {version}"),
                                None,
                            )
                        },
                        &observed_progress,
                    )
                    .await;
                match outcome {
                    Ok(entry) => {
                        let rank = channel_rank(&entry.channel);
                        if rank >= STABLE_CHANNEL_RANK {
                            return build_release(downloader, &version, entry);
                        }
                        if best_fallback
                            .as_ref()
                            .is_none_or(|(best_rank, _, _)| rank > *best_rank)
                        {
                            best_fallback = Some((rank, version, entry));
                        }
                    }
                    Err(error) => {
                        if observer_failed.load(Ordering::Relaxed) {
                            return Err(error);
                        }
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                    }
                }
            }
            if let Some((_, version, entry)) = best_fallback {
                return build_release(downloader, &version, entry);
            }
            Err(first_error.unwrap_or_else(|| {
                anyhow::anyhow!("no Velocity builds available for any candidate version")
            }))
        }
        (RequestedVersion::LatestSnapshot, None) => {
            let versions_ep = official_versions_endpoint(downloader.official())?;
            let candidates = downloader
                .query_catalog_with_progress(
                    versions_ep,
                    |catalog| catalog.velocity_versions(),
                    |list| candidate_versions(&list, true),
                    progress,
                )
                .await?;
            let mut first_error = None;
            for version in candidates.into_iter().take(MAX_LATEST_PROBE_VERSIONS) {
                let builds_ep = official_builds_endpoint(downloader.official(), &version)?;
                let observer_failed = AtomicBool::new(false);
                let observed_progress = |event: Event<'_>| {
                    let result = progress(event);
                    if result.is_err() {
                        observer_failed.store(true, Ordering::Relaxed);
                    }
                    result
                };
                let outcome = downloader
                    .query_catalog_with_progress(
                        builds_ep,
                        |catalog| catalog.velocity_builds(&version),
                        |entries| {
                            select_build(
                                entries,
                                VELOCITY_PROJECT_NAME,
                                &format!("Velocity {version}"),
                                None,
                            )
                        },
                        &observed_progress,
                    )
                    .await;
                match outcome {
                    Ok(entry) => return build_release(downloader, &version, entry),
                    Err(error) => {
                        if observer_failed.load(Ordering::Relaxed) {
                            return Err(error);
                        }
                        if first_error.is_none() {
                            first_error = Some(error);
                        }
                    }
                }
            }
            Err(first_error.unwrap_or_else(|| {
                anyhow::anyhow!("no Velocity snapshot builds available for any candidate version")
            }))
        }
        (version_spec, requested_id) => {
            let version = match version_spec {
                RequestedVersion::Exact(exact) => exact.to_owned(),
                RequestedVersion::Latest | RequestedVersion::LatestSnapshot => {
                    let include_snapshots = version_spec == RequestedVersion::LatestSnapshot;
                    let versions_ep = official_versions_endpoint(downloader.official())?;
                    downloader
                        .query_catalog_with_progress(
                            versions_ep,
                            |catalog| catalog.velocity_versions(),
                            |list| {
                                Ok(candidate_versions(&list, include_snapshots)?
                                    .into_iter()
                                    .next()
                                    .expect("candidate list is nonempty"))
                            },
                            progress,
                        )
                        .await?
                }
            };
            let builds_ep = official_builds_endpoint(downloader.official(), &version)?;
            downloader
                .query_catalog_with_progress(
                    builds_ep,
                    |catalog| catalog.velocity_builds(&version),
                    |entries| {
                        let selected = select_build(
                            entries,
                            VELOCITY_PROJECT_NAME,
                            &format!("Velocity {version}"),
                            requested_id,
                        )?;
                        build_release(downloader, &version, selected)
                    },
                    progress,
                )
                .await
        }
    }
}

fn parse_requested_version(input: Option<&str>) -> Result<RequestedVersion<'_>> {
    match input {
        None | Some("latest") => Ok(RequestedVersion::Latest),
        Some("latest-snapshot") => Ok(RequestedVersion::LatestSnapshot),
        Some(raw) => {
            ensure!(!raw.is_empty(), "Velocity version is empty");
            ensure!(is_valid_segment(raw), "invalid Velocity version: {raw:?}");
            Ok(RequestedVersion::Exact(raw))
        }
    }
}

fn parse_requested_build(input: Option<&str>) -> Result<Option<u64>> {
    match input {
        None | Some("latest") => Ok(None),
        Some(raw) => Ok(Some(parse_build_number(VELOCITY_PROJECT_NAME, raw)?)),
    }
}

/// Walks Fill v3 Velocity versions newest-first, filtering out hyphenated `-SNAPSHOT` versions
/// when `include_snapshots` is `false` (falling back to all valid versions if every version
/// contains `'-'`).
fn candidate_versions(list: &CoreVersionList, include_snapshots: bool) -> Result<Vec<String>> {
    let mut preferred = Vec::new();
    let mut all_valid = Vec::new();
    for version in &list.versions {
        if !is_valid_segment(version) {
            continue;
        }
        if !all_valid.contains(version) {
            all_valid.push(version.clone());
        }
        if (include_snapshots || !version.contains('-')) && !preferred.contains(version) {
            preferred.push(version.clone());
        }
    }
    let result = if preferred.is_empty() {
        all_valid
    } else {
        preferred
    };
    ensure!(!result.is_empty(), "no Velocity versions available");
    Ok(result)
}

fn build_release(
    downloader: &Downloader,
    version: &str,
    entry: CoreBuildEntry,
) -> Result<VelocityRelease> {
    let request = build_download_request(
        downloader,
        VELOCITY_PROJECT_NAME,
        &format!("Velocity {version}"),
        &entry,
    )?;
    let channel = (!entry.channel.is_empty()).then_some(entry.channel);
    VelocityRelease::new(
        version.to_owned(),
        entry.build.to_string(),
        channel,
        entry.filename,
        request,
    )
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolvedVelocityWire {
    velocity_version: String,
    build: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
    filename: String,
    url: Url,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    sha256: String,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::download::{
        DownloadOptions, DownloadSource,
        core::papermc::{decode_builds, decode_project_versions},
        sources::OfficialSource,
    };

    const VALID_SHA256: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn test_downloader() -> Downloader {
        Downloader::new(
            vec![Arc::new(OfficialSource::default()) as Arc<dyn DownloadSource>],
            DownloadOptions::default(),
            "kacco-test/1.0",
        )
        .unwrap()
    }

    #[test]
    fn velocity_version_selection_skips_snapshots_for_latest_and_includes_for_latest_snapshot() {
        let payload = br#"{
            "project": {"id": "velocity", "name": "Velocity"},
            "versions": {
                "4.0.0": ["4.3.2-SNAPSHOT", "4.3.1", "4.3.0"],
                "3.0.0": ["3.5.1", "3.3.0-SNAPSHOT"],
                "1.1.0": ["1.1.9"]
            }
        }"#;
        let list = decode_project_versions(payload).unwrap();
        assert_eq!(
            candidate_versions(&list, false).unwrap(),
            vec!["4.3.1", "4.3.0", "3.5.1", "1.1.9"]
        );
        assert_eq!(
            candidate_versions(&list, true).unwrap(),
            vec![
                "4.3.2-SNAPSHOT",
                "4.3.1",
                "4.3.0",
                "3.5.1",
                "3.3.0-SNAPSHOT",
                "1.1.9"
            ]
        );

        let only_snapshots = decode_project_versions(
            br#"{"versions": {"4.0.0": ["4.3.2-SNAPSHOT", "4.2.1-SNAPSHOT"]}}"#,
        )
        .unwrap();
        assert_eq!(
            candidate_versions(&only_snapshots, false).unwrap(),
            vec!["4.3.2-SNAPSHOT", "4.2.1-SNAPSHOT"]
        );

        let empty = decode_project_versions(br#"{"versions": {}}"#).unwrap();
        assert!(candidate_versions(&empty, false).is_err());
    }

    #[test]
    fn velocity_build_selection_enforces_channel_priority_https_sha256_and_codec_safety() {
        let builds = decode_builds(
            format!(
                r#"[
                    {{"id": 53, "channel": "BETA", "downloads": {{"server:default": {{"name": "velocity-4.3.2-SNAPSHOT-53.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 42342611, "url": "https://fill-data.papermc.io/v1/objects/53/velocity-4.3.2-SNAPSHOT-53.jar"}}}}}},
                    {{"id": 52, "channel": "ALPHA", "downloads": {{"server:default": {{"name": "velocity-4.3.2-SNAPSHOT-52.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 42342600, "url": "https://fill-data.papermc.io/v1/objects/52/velocity-4.3.2-SNAPSHOT-52.jar"}}}}}},
                    {{"id": 45, "channel": "STABLE", "downloads": {{"server:default": {{"name": "velocity-4.3.1-45.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 42342611, "url": "https://fill-data.papermc.io/v1/objects/45/velocity-4.3.1-45.jar"}}}}}}
                ]"#
            )
            .as_bytes(),
        )
        .unwrap();

        let latest = select_build(builds.clone(), VELOCITY_PROJECT_NAME, "Velocity 4.3.1", None)
            .unwrap();
        assert_eq!(latest.build, 45);
        assert_eq!(latest.channel, "STABLE");

        let explicit =
            select_build(builds, VELOCITY_PROJECT_NAME, "Velocity 4.3.2-SNAPSHOT", Some(53))
                .unwrap();
        assert_eq!(explicit.build, 53);

        let downloader = test_downloader();
        let release = build_release(&downloader, "4.3.1", latest).unwrap();
        assert_eq!(release.velocity_version(), "4.3.1");
        assert_eq!(release.build(), "45");
        assert_eq!(release.channel(), Some("STABLE"));
        assert_eq!(release.filename(), "velocity-4.3.1-45.jar");
        assert_eq!(release.size(), Some(42342611));
        assert_eq!(release.checksum().algorithm(), ChecksumAlgorithm::Sha256);

        let decoded = VelocityRelease::decode(&release.encode().unwrap()).unwrap();
        assert_eq!(decoded.velocity_version(), "4.3.1");
        assert_eq!(decoded.build(), "45");
        assert_eq!(decoded.checksum().value(), VALID_SHA256);

        // Enforce HTTPS when official endpoint is HTTPS.
        let insecure = CoreBuildEntry {
            build: 45,
            channel: "STABLE".into(),
            filename: "velocity-4.3.1-45.jar".into(),
            download_url: Some("http://fill-data.papermc.io/v1/objects/45/velocity.jar".into()),
            sha256: VALID_SHA256.into(),
            size: Some(100),
        };
        assert!(build_release(&downloader, "4.3.1", insecure).is_err());

        // Enforce valid SHA-256 digest.
        let bad_sha = CoreBuildEntry {
            build: 45,
            channel: "STABLE".into(),
            filename: "velocity-4.3.1-45.jar".into(),
            download_url: Some("https://fill-data.papermc.io/v1/objects/45/velocity.jar".into()),
            sha256: "deadbeef".into(),
            size: Some(100),
        };
        assert!(build_release(&downloader, "4.3.1", bad_sha).is_err());

        // Reject unsafe traversal filename in wire codec.
        let unsafe_wire = format!(
            r#"{{
                "velocity_version": "4.3.1",
                "build": "45",
                "filename": "../evil.jar",
                "url": "https://fill-data.papermc.io/v1/objects/45/velocity.jar",
                "sha256": "{VALID_SHA256}"
            }}"#
        );
        assert!(VelocityRelease::decode(unsafe_wire.as_bytes()).is_err());

        // Reject traversal in requested version or invalid build.
        assert!(parse_requested_version(Some("../4.3.1")).is_err());
        assert!(parse_requested_build(Some("0")).is_err());
        assert!(parse_requested_build(Some("abc")).is_err());
        assert_eq!(
            parse_requested_version(Some("latest-snapshot")).unwrap(),
            RequestedVersion::LatestSnapshot
        );
    }

    #[test]
    fn resolve_probes_latest_release_snapshot_and_exact_build_against_fill_v3() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            thread,
        };

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let base = format!("http://{addr}/v3");
        let base_for_server = base.clone();

        let server = thread::spawn(move || {
            for _ in 0..5 {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("");
                let (status, body) = match path {
                    "/v3/projects/velocity" => (
                        "200 OK",
                        r#"{"versions":{"4.0.0":["4.3.2-SNAPSHOT","4.3.1"],"3.0.0":["3.3.0-SNAPSHOT"]}}"#
                            .to_owned(),
                    ),
                    "/v3/projects/velocity/versions/4.3.1/builds" => (
                        "200 OK",
                        format!(
                            r#"[{{"id":45,"channel":"STABLE","downloads":{{"server:default":{{"name":"velocity-4.3.1-45.jar","checksums":{{"sha256":"{VALID_SHA256}"}},"size":100,"url":"{base_for_server}/objects/45/velocity.jar"}}}}}}]"#
                        ),
                    ),
                    "/v3/projects/velocity/versions/4.3.2-SNAPSHOT/builds" => (
                        "200 OK",
                        format!(
                            r#"[{{"id":53,"channel":"BETA","downloads":{{"server:default":{{"name":"velocity-4.3.2-SNAPSHOT-53.jar","checksums":{{"sha256":"{VALID_SHA256}"}},"size":200,"url":"{base_for_server}/objects/53/velocity.jar"}}}}}}]"#
                        ),
                    ),
                    "/v3/projects/velocity/versions/3.3.0-SNAPSHOT/builds" => (
                        "200 OK",
                        format!(
                            r#"[{{"id":10,"channel":"ALPHA","downloads":{{"server:default":{{"name":"velocity-3.3.0-SNAPSHOT-10.jar","checksums":{{"sha256":"{VALID_SHA256}"}},"size":300,"url":"{base_for_server}/objects/10/velocity.jar"}}}}}}]"#
                        ),
                    ),
                    _ => ("404 Not Found", "{}".to_owned()),
                };
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                stream.write_all(response.as_bytes()).unwrap();
            }
        });

        let endpoints = OfficialEndpoints {
            papermc_fill_api: base,
            ..OfficialEndpoints::default()
        };
        let downloader = Downloader::with_observer(
            vec![Arc::new(OfficialSource::with_endpoints(endpoints.clone()))
                as Arc<dyn DownloadSource>],
            DownloadOptions::default(),
            Some("kacco-test/1.0"),
            endpoints,
            None,
        )
        .unwrap();

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let latest = rt.block_on(resolve(&downloader, None, None)).unwrap();
        assert_eq!(latest.velocity_version(), "4.3.1");
        assert_eq!(latest.build(), "45");

        let snapshot = rt
            .block_on(resolve(&downloader, Some("latest-snapshot"), None))
            .unwrap();
        assert_eq!(snapshot.velocity_version(), "4.3.2-SNAPSHOT");
        assert_eq!(snapshot.build(), "53");
        assert_eq!(snapshot.channel(), Some("BETA"));

        let exact = rt
            .block_on(resolve(&downloader, Some("3.3.0-SNAPSHOT"), Some("10")))
            .unwrap();
        assert_eq!(exact.velocity_version(), "3.3.0-SNAPSHOT");
        assert_eq!(exact.build(), "10");

        server.join().unwrap();
    }
}
