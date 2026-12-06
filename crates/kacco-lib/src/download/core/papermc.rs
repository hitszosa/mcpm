//! PaperMC Fill v3 core resolution for Paper and Folia server builds, plus shared Fill v3
//! catalog decoders reused by [`crate::download::velocity`].

use std::{
    fmt,
    sync::atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use url::Url;

use super::{
    CoreKind, CoreRelease, MAX_LATEST_PROBE_VERSIONS, RequestedBuild, RequestedVersion,
    candidate_latest_mc_versions, select_latest_mc_version,
};
use crate::download::{
    CatalogEndpoint, Checksum, ChecksumAlgorithm, DownloadRequest, Downloader, Event,
    OfficialEndpoints, append_path_segments,
    catalog::{CoreBuildEntry, CoreVersionList},
};

/// Minimum [`channel_rank`] representing a stable/recommended Fill v3 build.
pub(crate) const STABLE_CHANNEL_RANK: u8 = 3;

/// Canonical upstream endpoint and single decoder for any PaperMC Fill v3 project's versions.
pub(crate) fn official_fill_versions_endpoint(
    endpoints: &OfficialEndpoints,
    project: &str,
) -> Result<CatalogEndpoint<CoreVersionList>> {
    Ok(CatalogEndpoint {
        url: append_path_segments(
            &endpoints.papermc_fill_api,
            &["projects", project],
            "PaperMC project",
        )?,
        decode: decode_project_versions,
    })
}

/// Canonical upstream endpoint and single decoder for any PaperMC Fill v3 version's build list.
pub(crate) fn official_fill_builds_endpoint(
    endpoints: &OfficialEndpoints,
    project: &str,
    version: &str,
    version_label: &str,
) -> Result<CatalogEndpoint<Vec<CoreBuildEntry>>> {
    Ok(CatalogEndpoint {
        url: append_path_segments(
            &endpoints.papermc_fill_api,
            &["projects", project, "versions", version, "builds"],
            version_label,
        )?,
        decode: decode_builds,
    })
}

/// Canonical upstream endpoint and single decoder for a PaperMC Fill v3 server core's versions.
pub(crate) fn official_versions_endpoint(
    endpoints: &OfficialEndpoints,
    kind: CoreKind,
) -> Result<CatalogEndpoint<CoreVersionList>> {
    official_fill_versions_endpoint(endpoints, project_id(kind)?)
}

/// Canonical upstream endpoint and single decoder for a PaperMC Fill v3 server core's build list.
pub(crate) fn official_builds_endpoint(
    endpoints: &OfficialEndpoints,
    kind: CoreKind,
    mc: &str,
) -> Result<CatalogEndpoint<Vec<CoreBuildEntry>>> {
    official_fill_builds_endpoint(endpoints, project_id(kind)?, mc, "Minecraft version")
}

pub(super) async fn resolve(
    downloader: &Downloader,
    kind: CoreKind,
    requested_mc: RequestedVersion<'_>,
    requested_build: RequestedBuild,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<CoreRelease> {
    if requested_mc == RequestedVersion::Latest && requested_build == RequestedBuild::Latest {
        let versions_ep = official_versions_endpoint(downloader.official(), kind)?;
        let candidates = downloader
            .query_catalog_with_progress(
                versions_ep,
                |catalog| catalog.core_versions(kind),
                |list| candidate_latest_mc_versions(kind, &list),
                progress,
            )
            .await?;
        let mut best_fallback: Option<(u8, String, CoreBuildEntry)> = None;
        let mut first_error = None;
        for mc in candidates.into_iter().take(MAX_LATEST_PROBE_VERSIONS) {
            let builds_ep = official_builds_endpoint(downloader.official(), kind, &mc)?;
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
                    |catalog| catalog.core_builds(kind, &mc),
                    |entries| select_build(entries, kind.name(), &format!("Minecraft {mc}"), None),
                    &observed_progress,
                )
                .await;
            match outcome {
                Ok(entry) => {
                    let rank = channel_rank(&entry.channel);
                    if rank >= STABLE_CHANNEL_RANK {
                        return build_release(downloader, kind, &mc, entry);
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
            return build_release(downloader, kind, &mc, entry);
        }
        return Err(first_error.unwrap_or_else(|| {
            anyhow::anyhow!(
                "no {} builds available for any candidate version",
                kind.name()
            )
        }));
    }

    let mc = match requested_mc {
        RequestedVersion::Exact(version) => version.to_owned(),
        RequestedVersion::Latest => {
            let versions_ep = official_versions_endpoint(downloader.official(), kind)?;
            downloader
                .query_catalog_with_progress(
                    versions_ep,
                    |catalog| catalog.core_versions(kind),
                    |list| select_latest_mc_version(kind, &list),
                    progress,
                )
                .await?
        }
    };

    let requested_id = match requested_build {
        RequestedBuild::Latest => None,
        RequestedBuild::Exact(id) => Some(id),
    };
    let builds_ep = official_builds_endpoint(downloader.official(), kind, &mc)?;
    downloader
        .query_catalog_with_progress(
            builds_ep,
            |catalog| catalog.core_builds(kind, &mc),
            |entries| {
                let selected =
                    select_build(entries, kind.name(), &format!("Minecraft {mc}"), requested_id)?;
                build_release(downloader, kind, &mc, selected)
            },
            progress,
        )
        .await
}

fn project_id(kind: CoreKind) -> Result<&'static str> {
    match kind {
        CoreKind::Paper => Ok("paper"),
        CoreKind::Folia => Ok("folia"),
        other => bail!("{other} is not a PaperMC Fill v3 project"),
    }
}

/// Selects either an explicit build id or the highest-ranked latest build for a Fill v3 version.
pub(crate) fn select_build(
    entries: Vec<CoreBuildEntry>,
    project_name: &str,
    version_desc: &str,
    requested_id: Option<u64>,
) -> Result<CoreBuildEntry> {
    match requested_id {
        Some(target_id) => entries
            .into_iter()
            .find(|entry| entry.build == target_id)
            .with_context(|| {
                format!("{project_name} build {target_id} is not available for {version_desc}")
            }),
        None => entries
            .into_iter()
            .max_by_key(|entry| (channel_rank(&entry.channel), entry.build))
            .with_context(|| format!("no {project_name} builds available for {version_desc}")),
    }
}

/// Orders Fill v3 release channels by stability (`STABLE`/`RECOMMENDED` > `BETA` > `ALPHA` > other).
pub(crate) fn channel_rank(channel: &str) -> u8 {
    if channel.eq_ignore_ascii_case("STABLE") || channel.eq_ignore_ascii_case("RECOMMENDED") {
        STABLE_CHANNEL_RANK
    } else if channel.eq_ignore_ascii_case("BETA") {
        2
    } else if channel.eq_ignore_ascii_case("ALPHA") {
        1
    } else {
        0
    }
}

/// Validates and normalizes a Fill v3 build entry into a SHA-256-verified HTTPS [`DownloadRequest`].
pub(crate) fn build_download_request(
    downloader: &Downloader,
    project_name: &str,
    version_desc: &str,
    entry: &CoreBuildEntry,
) -> Result<DownloadRequest> {
    let raw_url = entry.download_url.as_deref().with_context(|| {
        format!(
            "{project_name} build {} for {version_desc} is missing a server:default download URL",
            entry.build
        )
    })?;
    let parsed_url = Url::parse(raw_url).with_context(|| {
        format!(
            "invalid download URL {raw_url:?} for {project_name} build {}",
            entry.build
        )
    })?;
    let url = downloader.original_url(&parsed_url)?;
    ensure!(
        (url.scheme() == "https"
            || !downloader
                .official()
                .papermc_fill_api
                .starts_with("https://"))
            && url.host_str().is_some(),
        "{project_name} build {} download URL must use HTTPS: {url}",
        entry.build
    );
    let checksum = Checksum::new(ChecksumAlgorithm::Sha256, &entry.sha256)
        .with_context(|| format!("invalid SHA-256 for {project_name} build {}", entry.build))?;
    DownloadRequest::new(url, entry.size, vec![checksum])
}

fn build_release(
    downloader: &Downloader,
    kind: CoreKind,
    mc: &str,
    entry: CoreBuildEntry,
) -> Result<CoreRelease> {
    let request =
        build_download_request(downloader, kind.name(), &format!("Minecraft {mc}"), &entry)?;
    let channel = (!entry.channel.is_empty()).then_some(entry.channel);
    CoreRelease::new(
        kind,
        mc.to_owned(),
        entry.build.to_string(),
        channel,
        entry.filename,
        request,
    )
}

/// Decodes a PaperMC Fill v3 project catalog response preserving exact JSON version-group order.
pub(crate) fn decode_project_versions(bytes: &[u8]) -> Result<CoreVersionList> {
    let response: FillProjectResponse =
        serde_json::from_slice(bytes).context("invalid PaperMC Fill v3 project catalog")?;
    let versions = response
        .versions
        .0
        .into_iter()
        .flat_map(|(_, versions)| versions)
        .filter(|version| !version.trim().is_empty())
        .collect();
    Ok(CoreVersionList {
        current: None,
        versions,
    })
}

/// Decodes a PaperMC Fill v3 version builds array extracting `downloads["server:default"]`.
pub(crate) fn decode_builds(bytes: &[u8]) -> Result<Vec<CoreBuildEntry>> {
    let records: Vec<FillBuildRecord> =
        serde_json::from_slice(bytes).context("invalid PaperMC Fill v3 builds catalog")?;
    let mut entries = Vec::with_capacity(records.len());
    for record in records {
        let Some(download) = record
            .downloads
            .and_then(|downloads| downloads.server_default)
        else {
            continue;
        };
        entries.push(CoreBuildEntry {
            build: record.id,
            channel: record.channel.unwrap_or_default(),
            filename: download.name,
            download_url: Some(download.url),
            sha256: download.checksums.sha256,
            size: download.size,
        });
    }
    Ok(entries)
}

#[derive(Deserialize)]
struct FillProjectResponse {
    versions: OrderedVersionGroups,
}

/// Deserializes Fill v3 `"versions": { "<group>": ["<version>", ...] }` preserving exact JSON key
/// order without requiring `serde_json/preserve_order`.
pub(crate) struct OrderedVersionGroups(pub(crate) Vec<(String, Vec<String>)>);

impl<'de> Deserialize<'de> for OrderedVersionGroups {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct GroupsVisitor;

        impl<'de> Visitor<'de> for GroupsVisitor {
            type Value = OrderedVersionGroups;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a JSON object mapping version groups to version lists")
            }

            fn visit_map<A>(self, mut map: A) -> std::result::Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut groups = Vec::new();
                while let Some((group, versions)) = map.next_entry::<String, Vec<String>>()? {
                    groups.push((group, versions));
                }
                Ok(OrderedVersionGroups(groups))
            }
        }

        deserializer.deserialize_map(GroupsVisitor)
    }
}

#[derive(Deserialize)]
pub(crate) struct FillBuildRecord {
    pub(crate) id: u64,
    #[serde(default)]
    pub(crate) channel: Option<String>,
    #[serde(default)]
    pub(crate) downloads: Option<FillDownloads>,
}

#[derive(Deserialize)]
pub(crate) struct FillDownloads {
    #[serde(default, rename = "server:default")]
    pub(crate) server_default: Option<FillDownload>,
}

#[derive(Deserialize)]
pub(crate) struct FillDownload {
    pub(crate) name: String,
    pub(crate) checksums: FillChecksums,
    #[serde(default)]
    pub(crate) size: Option<u64>,
    pub(crate) url: String,
}

#[derive(Deserialize)]
pub(crate) struct FillChecksums {
    pub(crate) sha256: String,
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::download::{DownloadOptions, DownloadSource, sources::OfficialSource};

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
    fn fill_v3_versions_preserve_wire_order_and_skip_prereleases_for_latest() {
        // Key order intentionally conflicts with lexicographical sorting ("1.9" vs "1.21" vs "26.3").
        let payload = br#"{
            "project": {"id": "paper", "name": "Paper"},
            "versions": {
                "26.4": ["26.4-rc-1"],
                "26.3": ["26.3", "26.3-rc-3"],
                "1.21": ["1.21.11", "1.21.11-pre1", "1.21.10"],
                "1.9": ["1.9.4"]
            }
        }"#;
        let list = decode_project_versions(payload).unwrap();
        assert_eq!(
            list.versions,
            vec![
                "26.4-rc-1",
                "26.3",
                "26.3-rc-3",
                "1.21.11",
                "1.21.11-pre1",
                "1.21.10",
                "1.9.4",
            ]
        );
        assert_eq!(
            select_latest_mc_version(CoreKind::Paper, &list).unwrap(),
            "26.3"
        );

        let only_prereleases =
            decode_project_versions(br#"{"versions": {"26.4": ["26.4-rc-2", "26.4-rc-1"]}}"#)
                .unwrap();
        assert_eq!(
            select_latest_mc_version(CoreKind::Paper, &only_prereleases).unwrap(),
            "26.4-rc-2"
        );

        let empty = decode_project_versions(br#"{"versions": {}}"#).unwrap();
        assert!(select_latest_mc_version(CoreKind::Paper, &empty).is_err());
    }

    #[test]
    fn fill_v3_channel_priority_prefers_stable_and_falls_back_for_folia_alpha() {
        let paper_builds = decode_builds(
            format!(
                r#"[
                    {{"id": 215, "channel": "ALPHA", "downloads": {{"server:default": {{"name": "paper-215.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 100, "url": "https://fill-data.papermc.io/v1/objects/215/paper-215.jar"}}}}}},
                    {{"id": 214, "channel": "BETA", "downloads": {{"server:default": {{"name": "paper-214.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 100, "url": "https://fill-data.papermc.io/v1/objects/214/paper-214.jar"}}}}}},
                    {{"id": 213, "channel": "STABLE", "downloads": {{"other": {{"name": "ignored.jar"}}}}}},
                    {{"id": 212, "channel": "STABLE", "downloads": {{"server:default": {{"name": "paper-212.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 200, "url": "https://fill-data.papermc.io/v1/objects/212/paper-212.jar"}}, "extra:incomplete": {{"name": "ignored"}}}}}},
                    {{"id": 211, "channel": null, "downloads": {{"server:default": {{"name": "paper-211.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 150, "url": "https://fill-data.papermc.io/v1/objects/211/paper-211.jar"}}}}}}
                ]"#
            )
            .as_bytes(),
        )
        .unwrap();

        let selected = select_build(paper_builds.clone(), "Paper", "Minecraft 1.21.4", None).unwrap();
        assert_eq!(selected.build, 212);
        assert_eq!(selected.channel, "STABLE");

        let explicit =
            select_build(paper_builds.clone(), "Paper", "Minecraft 1.21.4", Some(215)).unwrap();
        assert_eq!(explicit.build, 215);
        assert!(select_build(paper_builds, "Paper", "Minecraft 1.21.4", Some(213)).is_err());

        let folia_builds = decode_builds(
            format!(
                r#"[
                    {{"id": 12, "channel": "EXPERIMENTAL", "downloads": {{"server:default": {{"name": "folia-12.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 100, "url": "https://fill-data.papermc.io/v1/objects/12/folia-12.jar"}}}}}},
                    {{"id": 11, "channel": "ALPHA", "downloads": {{"server:default": {{"name": "folia-11.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 100, "url": "https://fill-data.papermc.io/v1/objects/11/folia-11.jar"}}}}}},
                    {{"id": 10, "channel": "ALPHA", "downloads": {{"server:default": {{"name": "folia-10.jar", "checksums": {{"sha256": "{VALID_SHA256}"}}, "size": 100, "url": "https://fill-data.papermc.io/v1/objects/10/folia-10.jar"}}}}}}
                ]"#
            )
            .as_bytes(),
        )
        .unwrap();
        let folia = select_build(folia_builds, "Folia", "Minecraft 26.3", None).unwrap();
        assert_eq!(folia.build, 11);
        assert_eq!(folia.channel, "ALPHA");

        let downloader = test_downloader();
        let release = build_release(&downloader, CoreKind::Folia, "26.3", folia).unwrap();
        assert_eq!(release.filename(), "folia-11.jar");
        assert_eq!(release.size(), Some(100));
        assert_eq!(release.checksum().algorithm(), ChecksumAlgorithm::Sha256);

        let insecure_entry = CoreBuildEntry {
            build: 1,
            channel: "STABLE".into(),
            filename: "paper-1.jar".into(),
            download_url: Some("http://fill-data.papermc.io/v1/objects/1/paper-1.jar".into()),
            sha256: VALID_SHA256.into(),
            size: Some(10),
        };
        assert!(build_release(&downloader, CoreKind::Paper, "1.21.4", insecure_entry).is_err());

        let bad_hash_entry = CoreBuildEntry {
            build: 1,
            channel: "STABLE".into(),
            filename: "paper-1.jar".into(),
            download_url: Some("https://fill-data.papermc.io/v1/objects/1/paper-1.jar".into()),
            sha256: "not-a-sha256".into(),
            size: Some(10),
        };
        assert!(build_release(&downloader, CoreKind::Paper, "1.21.4", bad_hash_entry).is_err());
    }
}
