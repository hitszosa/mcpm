//! Purpur v2 server core resolution and MD5-verified artifact construction.

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

use super::{
    CoreKind, CoreRelease, MAX_LATEST_PROBE_VERSIONS, RequestedBuild, RequestedVersion,
    candidate_latest_mc_versions, select_latest_mc_version,
};
use crate::download::{
    CatalogEndpoint, Checksum, ChecksumAlgorithm, DownloadRequest, Downloader, Event,
    OfficialEndpoints, append_path_segments,
    catalog::{CoreVersionList, PurpurBuildDetail, PurpurBuildList},
    is_valid_segment,
};

/// Canonical upstream endpoint and single decoder for Purpur's supported Minecraft versions.
pub(crate) fn official_versions_endpoint(
    endpoints: &OfficialEndpoints,
) -> Result<CatalogEndpoint<CoreVersionList>> {
    Ok(CatalogEndpoint {
        url: append_path_segments(&endpoints.purpur_api, &["purpur"], "Purpur project")?,
        decode: decode_project_versions,
    })
}

/// Canonical upstream endpoint and single decoder for Purpur's build index for `mc`.
pub(crate) fn official_builds_endpoint(
    endpoints: &OfficialEndpoints,
    mc: &str,
) -> Result<CatalogEndpoint<PurpurBuildList>> {
    Ok(CatalogEndpoint {
        url: append_path_segments(&endpoints.purpur_api, &["purpur", mc], "Minecraft version")?,
        decode: decode_builds,
    })
}

/// Canonical upstream endpoint and single decoder for a single Purpur build's metadata.
pub(crate) fn official_build_detail_endpoint(
    endpoints: &OfficialEndpoints,
    mc: &str,
    build: &str,
) -> Result<CatalogEndpoint<PurpurBuildDetail>> {
    Ok(CatalogEndpoint {
        url: append_path_segments(
            &endpoints.purpur_api,
            &["purpur", mc, build],
            "Purpur build",
        )?,
        decode: decode_build_detail,
    })
}

pub(super) async fn resolve(
    downloader: &Downloader,
    requested_mc: RequestedVersion<'_>,
    requested_build: RequestedBuild,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<CoreRelease> {
    let (mc, build_id) =
        if requested_mc == RequestedVersion::Latest && requested_build == RequestedBuild::Latest {
            let versions_ep = official_versions_endpoint(downloader.official())?;
            let candidates = downloader
                .query_catalog_with_progress(
                    versions_ep,
                    |catalog| catalog.core_versions(CoreKind::Purpur),
                    |list| candidate_latest_mc_versions(CoreKind::Purpur, &list),
                    progress,
                )
                .await?;
            let mut resolved = None;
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
                match downloader
                    .query_catalog_with_progress(
                        builds_ep,
                        |catalog| catalog.purpur_builds(&mc),
                        |list| select_latest_build(list, &mc),
                        &observed_progress,
                    )
                    .await
                {
                    Ok(build_id) => {
                        resolved = Some((mc, build_id));
                        break;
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
            resolved.ok_or_else(|| {
                first_error.unwrap_or_else(|| {
                    anyhow::anyhow!("no Purpur builds available for any candidate version")
                })
            })?
        } else {
            let mc = match requested_mc {
                RequestedVersion::Exact(version) => version.to_owned(),
                RequestedVersion::Latest => {
                    let versions_ep = official_versions_endpoint(downloader.official())?;
                    downloader
                        .query_catalog_with_progress(
                            versions_ep,
                            |catalog| catalog.core_versions(CoreKind::Purpur),
                            |list| select_latest_mc_version(CoreKind::Purpur, &list),
                            progress,
                        )
                        .await?
                }
            };
            let build_id = match requested_build {
                RequestedBuild::Exact(id) => id.to_string(),
                RequestedBuild::Latest => {
                    let builds_ep = official_builds_endpoint(downloader.official(), &mc)?;
                    downloader
                        .query_catalog_with_progress(
                            builds_ep,
                            |catalog| catalog.purpur_builds(&mc),
                            |list| select_latest_build(list, &mc),
                            progress,
                        )
                        .await?
                }
            };
            (mc, build_id)
        };

    let purpur_api = downloader.official().purpur_api.as_str();
    let detail_ep = official_build_detail_endpoint(downloader.official(), &mc, &build_id)?;
    downloader
        .query_catalog_with_progress(
            detail_ep,
            |catalog| catalog.purpur_build_detail(&mc, &build_id),
            |detail| build_release(purpur_api, &mc, &build_id, detail),
            progress,
        )
        .await
}

fn select_latest_build(list: PurpurBuildList, mc: &str) -> Result<String> {
    let selected = list
        .latest
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            list.all
                .into_iter()
                .rev()
                .find(|value| !value.trim().is_empty())
        })
        .with_context(|| format!("no Purpur builds available for Minecraft {mc}"))?;
    ensure!(
        is_valid_segment(&selected),
        "invalid Purpur build identifier {selected:?} for Minecraft {mc}"
    );
    Ok(selected)
}

fn build_release(
    purpur_api: &str,
    mc: &str,
    expected_build: &str,
    detail: PurpurBuildDetail,
) -> Result<CoreRelease> {
    ensure!(
        detail.result == "SUCCESS",
        "Purpur build {expected_build} for Minecraft {mc} did not succeed (result: {:?})",
        detail.result
    );
    ensure!(
        detail.build == expected_build,
        "Purpur returned build {:?} instead of {expected_build:?} for Minecraft {mc}",
        detail.build
    );
    let raw_md5 = detail.md5.with_context(|| {
        format!("Purpur build {expected_build} for Minecraft {mc} is missing an MD5 checksum")
    })?;
    let checksum = Checksum::new(ChecksumAlgorithm::Md5, &raw_md5)
        .with_context(|| format!("invalid MD5 checksum for Purpur build {expected_build}"))?;
    let download_url = append_path_segments(
        purpur_api,
        &["purpur", mc, &detail.build, "download"],
        "Purpur download path",
    )?;
    let filename = format!("purpur-{mc}-{}.jar", detail.build);
    let request = DownloadRequest::new(download_url, None, vec![checksum])?;
    CoreRelease::new(
        CoreKind::Purpur,
        mc.to_owned(),
        detail.build,
        None,
        filename,
        request,
    )
}

fn decode_project_versions(bytes: &[u8]) -> Result<CoreVersionList> {
    let response: PurpurProjectResponse =
        serde_json::from_slice(bytes).context("invalid Purpur v2 project catalog")?;
    let current = response
        .metadata
        .and_then(|meta| meta.current)
        .filter(|value| !value.trim().is_empty());
    let mut versions: Vec<String> = response
        .versions
        .into_iter()
        .filter(|version| !version.trim().is_empty())
        .collect();
    // Purpur returns versions in ascending order; reverse to newest-first.
    versions.reverse();
    Ok(CoreVersionList { current, versions })
}

fn decode_builds(bytes: &[u8]) -> Result<PurpurBuildList> {
    let response: PurpurVersionResponse =
        serde_json::from_slice(bytes).context("invalid Purpur v2 builds catalog")?;
    Ok(PurpurBuildList {
        latest: response.builds.latest,
        all: response.builds.all.unwrap_or_default(),
    })
}

fn decode_build_detail(bytes: &[u8]) -> Result<PurpurBuildDetail> {
    let response: PurpurBuildDetailResponse =
        serde_json::from_slice(bytes).context("invalid Purpur v2 build detail JSON")?;
    Ok(PurpurBuildDetail {
        build: response.build,
        result: response.result.unwrap_or_default(),
        md5: response.md5,
    })
}

#[derive(Deserialize)]
struct PurpurProjectResponse {
    #[serde(default)]
    metadata: Option<PurpurMetadata>,
    versions: Vec<String>,
}

#[derive(Deserialize)]
struct PurpurMetadata {
    #[serde(default)]
    current: Option<String>,
}

#[derive(Deserialize)]
struct PurpurVersionResponse {
    builds: PurpurBuildsField,
}

#[derive(Deserialize)]
struct PurpurBuildsField {
    #[serde(default)]
    latest: Option<String>,
    #[serde(default)]
    all: Option<Vec<String>>,
}

#[derive(Deserialize)]
struct PurpurBuildDetailResponse {
    build: String,
    #[serde(default)]
    result: Option<String>,
    #[serde(default)]
    md5: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    const API: &str = "https://api.purpurmc.org/v2/";

    #[test]
    fn purpur_versions_prefer_metadata_current_and_fallback_to_last_release() {
        let with_current = decode_project_versions(
            br#"{
                "project": "purpur",
                "metadata": {"current": "1.21.4"},
                "versions": ["1.14.1", "1.21.4", "26.3", "26.4-rc1"]
            }"#,
        )
        .unwrap();
        assert_eq!(
            select_latest_mc_version(CoreKind::Purpur, &with_current).unwrap(),
            "1.21.4"
        );

        let without_current = decode_project_versions(
            br#"{
                "project": "purpur",
                "versions": ["1.14.1", "1.21.4", "26.3", "26.4-rc1"]
            }"#,
        )
        .unwrap();
        assert_eq!(
            select_latest_mc_version(CoreKind::Purpur, &without_current).unwrap(),
            "26.3"
        );
    }

    #[test]
    fn purpur_build_detail_rejects_failed_builds_and_validates_md5() {
        let ok = decode_build_detail(
            br#"{
                "project": "purpur",
                "version": "1.21.4",
                "build": "2416",
                "result": "SUCCESS",
                "md5": "E3832B46EFA4A2A56D31BC7CE26DF6F0"
            }"#,
        )
        .unwrap();
        let release = build_release(API, "1.21.4", "2416", ok).unwrap();
        assert_eq!(release.build(), "2416");
        assert_eq!(release.filename(), "purpur-1.21.4-2416.jar");
        assert_eq!(
            release.download_url().as_str(),
            "https://api.purpurmc.org/v2/purpur/1.21.4/2416/download"
        );
        assert_eq!(release.checksum().algorithm(), ChecksumAlgorithm::Md5);
        assert_eq!(
            release.checksum().value(),
            "e3832b46efa4a2a56d31bc7ce26df6f0"
        );

        let failed_null_md5 =
            decode_build_detail(br#"{"build": "2415", "result": "FAILURE", "md5": null}"#).unwrap();
        assert!(build_release(API, "1.21.4", "2415", failed_null_md5).is_err());

        let failed_with_md5 = decode_build_detail(
            br#"{"build": "2415", "result": "FAILURE", "md5": "e3832b46efa4a2a56d31bc7ce26df6f0"}"#,
        )
        .unwrap();
        assert!(build_release(API, "1.21.4", "2415", failed_with_md5).is_err());

        let bad_md5 =
            decode_build_detail(br#"{"build": "2416", "result": "SUCCESS", "md5": "too-short"}"#)
                .unwrap();
        assert!(build_release(API, "1.21.4", "2416", bad_md5).is_err());

        let wrong_build = decode_build_detail(
            br#"{"build": "2417", "result": "SUCCESS", "md5": "e3832b46efa4a2a56d31bc7ce26df6f0"}"#,
        )
        .unwrap();
        assert!(build_release(API, "1.21.4", "2416", wrong_build).is_err());

        let unsafe_latest =
            decode_builds(br#"{"builds": {"latest": "../evil", "all": ["2416"]}}"#).unwrap();
        assert!(select_latest_build(unsafe_latest, "1.21.4").is_err());

        let null_latest =
            decode_builds(br#"{"builds": {"latest": null, "all": ["2415", "2416"]}}"#).unwrap();
        assert_eq!(select_latest_build(null_latest, "1.21.4").unwrap(), "2416");

        let null_all = decode_builds(br#"{"builds": {"latest": null, "all": null}}"#).unwrap();
        assert!(select_latest_build(null_all, "1.21.4").is_err());

        let null_result = decode_build_detail(
            br#"{"build": "2416", "result": null, "md5": "e3832b46efa4a2a56d31bc7ce26df6f0"}"#,
        )
        .unwrap();
        assert!(build_release(API, "1.21.4", "2416", null_result).is_err());
    }
}
