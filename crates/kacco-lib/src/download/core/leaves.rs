//! LeavesMC v2 server core resolution and SHA-256-verified artifact construction.

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use url::Url;

use super::{
    CoreKind, CoreRelease, MAX_LATEST_PROBE_VERSIONS, RequestedBuild, RequestedVersion,
    candidate_latest_mc_versions, is_safe_core_filename, select_latest_mc_version,
};
use crate::download::{
    CatalogEndpoint, Checksum, ChecksumAlgorithm, DownloadRequest, Downloader, Event,
    OfficialEndpoints, append_path_segments,
    catalog::{CoreBuildEntry, CoreVersionList},
};

/// Canonical upstream endpoint and single decoder for LeavesMC's supported Minecraft versions.
pub(crate) fn official_versions_endpoint(
    endpoints: &OfficialEndpoints,
) -> Result<CatalogEndpoint<CoreVersionList>> {
    Ok(CatalogEndpoint {
        url: append_path_segments(
            &endpoints.leaves_api,
            &["projects", "leaves"],
            "Leaves project",
        )?,
        decode: decode_project_versions,
    })
}

/// Canonical upstream endpoint and single decoder for LeavesMC's build list for `mc`.
pub(crate) fn official_builds_endpoint(
    endpoints: &OfficialEndpoints,
    mc: &str,
) -> Result<CatalogEndpoint<Vec<CoreBuildEntry>>> {
    Ok(CatalogEndpoint {
        url: append_path_segments(
            &endpoints.leaves_api,
            &["projects", "leaves", "versions", mc, "builds"],
            "Minecraft version",
        )?,
        decode: decode_builds,
    })
}

pub(super) async fn resolve(
    downloader: &Downloader,
    requested_mc: RequestedVersion<'_>,
    requested_build: RequestedBuild,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<CoreRelease> {
    let leaves_api = downloader.official().leaves_api.as_str();
    if requested_mc == RequestedVersion::Latest && requested_build == RequestedBuild::Latest {
        let versions_ep = official_versions_endpoint(downloader.official())?;
        let candidates = downloader
            .query_catalog_with_progress(
                versions_ep,
                |catalog| catalog.core_versions(CoreKind::Leaves),
                |list| candidate_latest_mc_versions(CoreKind::Leaves, &list),
                progress,
            )
            .await?;
        let mut best_fallback: Option<(u8, String, CoreBuildEntry)> = None;
        let mut first_error = None;
        for mc in candidates.into_iter().take(MAX_LATEST_PROBE_VERSIONS) {
            let builds_ep = official_builds_endpoint(downloader.official(), &mc)?;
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
                    |catalog| catalog.core_builds(CoreKind::Leaves, &mc),
                    |entries| select_build(entries, &mc, RequestedBuild::Latest),
                    &observed_progress,
                )
                .await;
            match outcome {
                Ok(entry) => {
                    let rank = channel_rank(&entry.channel);
                    if rank >= STABLE_CHANNEL_RANK {
                        return build_release(downloader, leaves_api, &mc, entry);
                    }
                    if best_fallback
                        .as_ref()
                        .is_none_or(|(best_rank, _, _)| rank > *best_rank)
                    {
                        best_fallback = Some((rank, mc, entry));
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
        if let Some((_, mc, entry)) = best_fallback {
            return build_release(downloader, leaves_api, &mc, entry);
        }
        return Err(first_error.unwrap_or_else(|| {
            anyhow::anyhow!("no Leaves builds available for any candidate version")
        }));
    }

    let mc = match requested_mc {
        RequestedVersion::Exact(version) => version.to_owned(),
        RequestedVersion::Latest => {
            let versions_ep = official_versions_endpoint(downloader.official())?;
            downloader
                .query_catalog_with_progress(
                    versions_ep,
                    |catalog| catalog.core_versions(CoreKind::Leaves),
                    |list| select_latest_mc_version(CoreKind::Leaves, &list),
                    progress,
                )
                .await?
        }
    };

    let builds_ep = official_builds_endpoint(downloader.official(), &mc)?;
    downloader
        .query_catalog_with_progress(
            builds_ep,
            |catalog| catalog.core_builds(CoreKind::Leaves, &mc),
            |entries| {
                let selected = select_build(entries, &mc, requested_build)?;
                build_release(downloader, leaves_api, &mc, selected)
            },
            progress,
        )
        .await
}

fn select_build(
    entries: Vec<CoreBuildEntry>,
    mc: &str,
    requested: RequestedBuild,
) -> Result<CoreBuildEntry> {
    match requested {
        RequestedBuild::Exact(target_id) => entries
            .into_iter()
            .find(|entry| entry.build == target_id)
            .with_context(|| {
                format!("Leaves build {target_id} is not available for Minecraft {mc}")
            }),
        RequestedBuild::Latest => entries
            .into_iter()
            .max_by_key(|entry| (channel_rank(&entry.channel), entry.build))
            .with_context(|| format!("no Leaves builds available for Minecraft {mc}")),
    }
}

const STABLE_CHANNEL_RANK: u8 = 1;

fn channel_rank(channel: &str) -> u8 {
    if channel.eq_ignore_ascii_case("default") {
        STABLE_CHANNEL_RANK
    } else {
        0
    }
}

fn build_release(
    downloader: &Downloader,
    leaves_api: &str,
    mc: &str,
    entry: CoreBuildEntry,
) -> Result<CoreRelease> {
    ensure!(
        is_safe_core_filename(&entry.filename),
        "invalid Leaves download filename: {:?}",
        entry.filename
    );
    let build_str = entry.build.to_string();
    let download_url = match entry.download_url {
        Some(raw) => {
            let parsed = Url::parse(&raw).with_context(|| {
                format!(
                    "invalid download URL {raw:?} for Leaves build {}",
                    entry.build
                )
            })?;
            let url = downloader.original_url(&parsed)?;
            ensure!(
                (url.scheme() == "https" || !leaves_api.starts_with("https://"))
                    && url.host_str().is_some(),
                "Leaves build {} download URL must use HTTPS: {url}",
                entry.build
            );
            url
        }
        None => append_path_segments(
            leaves_api,
            &[
                "projects",
                "leaves",
                "versions",
                mc,
                "builds",
                &build_str,
                "downloads",
                &entry.filename,
            ],
            "Leaves download filename",
        )?,
    };
    let checksum = Checksum::new(ChecksumAlgorithm::Sha256, &entry.sha256)
        .with_context(|| format!("invalid SHA-256 for Leaves build {}", entry.build))?;
    let request = DownloadRequest::new(download_url, entry.size, vec![checksum])?;
    let channel = (!entry.channel.is_empty()).then_some(entry.channel);
    CoreRelease::new(
        CoreKind::Leaves,
        mc.to_owned(),
        build_str,
        channel,
        entry.filename,
        request,
    )
}

fn decode_project_versions(bytes: &[u8]) -> Result<CoreVersionList> {
    let response: LeavesProjectResponse =
        serde_json::from_slice(bytes).context("invalid LeavesMC v2 project catalog")?;
    let mut versions: Vec<String> = response
        .versions
        .into_iter()
        .filter(|version| !version.trim().is_empty())
        .collect();
    // LeavesMC returns versions in ascending order; reverse to newest-first.
    versions.reverse();
    Ok(CoreVersionList {
        current: None,
        versions,
    })
}

fn decode_builds(bytes: &[u8]) -> Result<Vec<CoreBuildEntry>> {
    let response: LeavesBuildsResponse =
        serde_json::from_slice(bytes).context("invalid LeavesMC v2 builds catalog")?;
    let mut entries = Vec::with_capacity(response.builds.len());
    for record in response.builds {
        let Some(application) = record.downloads.and_then(|downloads| downloads.application) else {
            continue;
        };
        entries.push(CoreBuildEntry {
            build: record.build,
            channel: record.channel.unwrap_or_default(),
            filename: application.name,
            download_url: None,
            sha256: application.sha256,
            size: None,
        });
    }
    // LeavesMC returns builds in ascending order; reverse to newest-first.
    entries.reverse();
    Ok(entries)
}

#[derive(Deserialize)]
struct LeavesProjectResponse {
    versions: Vec<String>,
}

#[derive(Deserialize)]
struct LeavesBuildsResponse {
    builds: Vec<LeavesBuildRecord>,
}

#[derive(Deserialize)]
struct LeavesBuildRecord {
    build: u64,
    #[serde(default)]
    channel: Option<String>,
    #[serde(default)]
    downloads: Option<LeavesDownloads>,
}

#[derive(Deserialize)]
struct LeavesDownloads {
    #[serde(default)]
    application: Option<LeavesDownloadArtifact>,
}

#[derive(Deserialize)]
struct LeavesDownloadArtifact {
    name: String,
    sha256: String,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::download::{DownloadOptions, DownloadSource, sources::OfficialSource};

    const API: &str = "https://api.leavesmc.org/v2/";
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
    fn leaves_versions_reverse_ascending_order_and_skip_prereleases() {
        let list = decode_project_versions(
            br#"{"versions": ["1.19", "1.21.4", "1.21.11", "1.21.12-pre1"]}"#,
        )
        .unwrap();
        assert_eq!(
            list.versions,
            vec!["1.21.12-pre1", "1.21.11", "1.21.4", "1.19"]
        );
        assert_eq!(
            select_latest_mc_version(CoreKind::Leaves, &list).unwrap(),
            "1.21.11"
        );
    }

    #[test]
    fn leaves_prefers_default_channel_over_experimental_and_rejects_unsafe_filename() {
        let builds = decode_builds(
            format!(
                r#"{{
                    "builds": [
                        {{"build": 80, "channel": "default", "downloads": {{"application": {{"name": "leaves-1.21.4.jar", "sha256": "{VALID_SHA256}"}}}}}},
                        {{"build": 82, "channel": "default", "downloads": {{"application": {{"name": "leaves-1.21.4.jar", "sha256": "{VALID_SHA256}"}}}}}},
                        {{"build": 83, "channel": "experimental", "downloads": {{"application": {{"name": "leaves-1.21.4-exp.jar", "sha256": "{VALID_SHA256}"}}}}}}
                    ]
                }}"#
            )
            .as_bytes(),
        )
        .unwrap();

        let selected = select_build(builds.clone(), "1.21.4", RequestedBuild::Latest).unwrap();
        assert_eq!(selected.build, 82);
        assert_eq!(selected.channel, "default");

        let explicit = select_build(builds, "1.21.4", RequestedBuild::Exact(83)).unwrap();
        assert_eq!(explicit.build, 83);
        assert_eq!(explicit.channel, "experimental");

        let downloader = test_downloader();
        let release = build_release(&downloader, API, "1.21.4", selected).unwrap();
        assert_eq!(
            release.download_url().as_str(),
            "https://api.leavesmc.org/v2/projects/leaves/versions/1.21.4/builds/82/downloads/leaves-1.21.4.jar"
        );
        assert_eq!(release.checksum().algorithm(), ChecksumAlgorithm::Sha256);

        // Falls back to experimental when no default builds exist.
        let exp_only = decode_builds(
            format!(
                r#"{{
                    "builds": [
                        {{"build": 1, "channel": "experimental", "downloads": {{"application": {{"name": "leaves-1.jar", "sha256": "{VALID_SHA256}"}}}}}},
                        {{"build": 2, "channel": "experimental", "downloads": {{"application": {{"name": "leaves-2.jar", "sha256": "{VALID_SHA256}"}}}}}}
                    ]
                }}"#
            )
            .as_bytes(),
        )
        .unwrap();
        assert_eq!(
            select_build(exp_only, "1.21.4", RequestedBuild::Latest)
                .unwrap()
                .build,
            2
        );

        for bad_name in [
            "",
            ".",
            "..",
            "../evil.jar",
            "sub/leaves.jar",
            "sub\\leaves.jar",
            "leaves.jar?x=1",
            "leaves.jar#frag",
            "leaves 1.jar",
        ] {
            let entry = CoreBuildEntry {
                build: 82,
                channel: "default".into(),
                filename: bad_name.into(),
                download_url: None,
                sha256: VALID_SHA256.into(),
                size: None,
            };
            assert!(
                build_release(&downloader, API, "1.21.4", entry).is_err(),
                "expected unsafe filename {bad_name:?} to be rejected"
            );
        }
    }
}
