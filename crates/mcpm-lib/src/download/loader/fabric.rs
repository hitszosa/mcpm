//! Fabric loader and installer resolution and official Maven JAR URL construction.

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use url::Url;

use super::{InstallerRelease, InstallerKind, finalize_release};
use crate::download::{
    CatalogEndpoint, Downloader, Event, OfficialEndpoints, append_path_segments,
    catalog::{FabricInstallerEntry, FabricLoaderEntry},
};

/// Canonical upstream endpoint and single decoder for Fabric loader versions for `mc`.
pub(crate) fn official_loaders_endpoint(
    endpoints: &OfficialEndpoints,
    mc: &str,
) -> Result<CatalogEndpoint<Vec<FabricLoaderEntry>>> {
    Ok(CatalogEndpoint {
        url: append_path_segments(&endpoints.fabric_loaders, &[mc], "Minecraft version")?,
        decode: decode_fabric_loaders,
    })
}

/// Canonical upstream endpoint and single decoder for Fabric installer versions.
pub(crate) fn official_installers_endpoint(
    endpoints: &OfficialEndpoints,
) -> Result<CatalogEndpoint<Vec<FabricInstallerEntry>>> {
    Ok(CatalogEndpoint {
        url: Url::parse(&endpoints.fabric_installers)?,
        decode: decode_fabric_installers,
    })
}

pub(super) async fn resolve(
    downloader: &Downloader,
    mc: &str,
    requested: Option<&str>,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<InstallerRelease> {
    let fabric_maven = downloader.official().fabric_maven.as_str();
    let loaders_official = official_loaders_endpoint(downloader.official(), mc)?;
    let loader = downloader
        .query_catalog_with_progress(
            loaders_official,
            |catalog| catalog.fabric_loaders(mc),
            |entries| select_loader(entries, mc, requested),
            progress,
        )
        .await?;

    let installers_official = official_installers_endpoint(downloader.official())?;
    let jar_url = downloader
        .query_catalog_with_progress(
            installers_official,
            |catalog| catalog.fabric_installers(),
            |entries| {
                let installer = select_installer(entries)?;
                installer_jar_url_from(fabric_maven, &installer.maven_coord)
            },
            progress,
        )
        .await?;

    finalize_release(
        downloader,
        InstallerKind::Fabric,
        loader.version,
        jar_url,
        progress,
    )
    .await
}

fn select_loader(
    entries: Vec<FabricLoaderEntry>,
    mc: &str,
    requested: Option<&str>,
) -> Result<FabricLoaderEntry> {
    if let Some(input) = requested {
        return entries
            .into_iter()
            .find(|entry| entry.version == input)
            .with_context(|| {
                format!("Fabric loader version {input:?} is not available for Minecraft {mc}")
            });
    }

    let mut iter = entries.into_iter();
    let first = iter
        .next()
        .with_context(|| format!("no Fabric loader versions available for Minecraft {mc}"))?;
    if first.stable {
        return Ok(first);
    }
    Ok(iter.find(|entry| entry.stable).unwrap_or(first))
}

fn select_installer(entries: Vec<FabricInstallerEntry>) -> Result<FabricInstallerEntry> {
    let mut iter = entries.into_iter();
    let first = iter
        .next()
        .context("no Fabric installer versions available")?;
    if first.stable {
        return Ok(first);
    }
    Ok(iter.find(|entry| entry.stable).unwrap_or(first))
}

fn installer_jar_url_from(fabric_maven: &str, maven_coord: &str) -> Result<Url> {
    let (coord, ext) = match maven_coord.rsplit_once('@') {
        Some((coord, ext)) => {
            ensure!(
                !ext.is_empty(),
                "invalid Fabric installer Maven coordinate: {maven_coord:?}"
            );
            (coord, ext)
        }
        None => (maven_coord, "jar"),
    };
    let mut parts = coord.split(':');
    let (Some(group), Some(artifact), Some(version), classifier, None) = (
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
        parts.next(),
    ) else {
        bail!("invalid Fabric installer Maven coordinate: {maven_coord:?}");
    };
    ensure!(
        !group.is_empty()
            && !artifact.is_empty()
            && !version.is_empty()
            && classifier.is_none_or(|value| !value.is_empty()),
        "invalid Fabric installer Maven coordinate: {maven_coord:?}"
    );
    let file_name = match classifier {
        Some(classifier) => format!("{artifact}-{version}-{classifier}.{ext}"),
        None => format!("{artifact}-{version}.{ext}"),
    };
    let mut segments: Vec<&str> = group.split('.').collect();
    ensure!(
        !segments.is_empty() && segments.iter().all(|segment| !segment.is_empty()),
        "invalid Fabric installer Maven group: {maven_coord:?}"
    );
    segments.push(artifact);
    segments.push(version);
    segments.push(&file_name);
    append_path_segments(fabric_maven, &segments, "Fabric Maven coordinate")
        .with_context(|| format!("invalid Fabric installer Maven coordinate: {maven_coord:?}"))
}

fn decode_fabric_loaders(bytes: &[u8]) -> Result<Vec<FabricLoaderEntry>> {
    let records: Vec<FabricLoaderRecord> =
        serde_json::from_slice(bytes).context("invalid Fabric loader catalog")?;
    Ok(records
        .into_iter()
        .filter(|record| !record.loader.version.trim().is_empty())
        .map(|record| FabricLoaderEntry {
            version: record.loader.version,
            stable: record.loader.stable,
        })
        .collect())
}

fn decode_fabric_installers(bytes: &[u8]) -> Result<Vec<FabricInstallerEntry>> {
    let records: Vec<FabricInstallerRecord> =
        serde_json::from_slice(bytes).context("invalid Fabric installer catalog")?;
    Ok(records
        .into_iter()
        .filter(|record| !record.version.trim().is_empty() && !record.maven.trim().is_empty())
        .map(|record| FabricInstallerEntry {
            version: record.version,
            maven_coord: record.maven,
            stable: record.stable,
        })
        .collect())
}

#[derive(Deserialize)]
struct FabricLoaderRecord {
    loader: FabricLoaderMeta,
}

#[derive(Deserialize)]
struct FabricLoaderMeta {
    version: String,
    stable: bool,
}

#[derive(Deserialize)]
struct FabricInstallerRecord {
    version: String,
    maven: String,
    stable: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loader(version: &str, stable: bool) -> FabricLoaderEntry {
        FabricLoaderEntry {
            version: version.to_owned(),
            stable,
        }
    }

    #[test]
    fn loader_selection_prefers_first_stable_falls_back_to_first_and_supports_exact_match() {
        let mixed = vec![
            loader("0.16.11-beta.1", false),
            loader("0.16.10", true),
            loader("0.16.9", true),
        ];
        assert_eq!(
            select_loader(mixed.clone(), "1.21.4", None)
                .unwrap()
                .version,
            "0.16.10"
        );
        assert_eq!(
            select_loader(mixed.clone(), "1.21.4", Some("0.16.11-beta.1"))
                .unwrap()
                .version,
            "0.16.11-beta.1"
        );
        assert!(select_loader(mixed, "1.21.4", Some("0.15.0")).is_err());

        let all_unstable = vec![loader("0.17.0-beta.2", false), loader("0.17.0-beta.1", false)];
        assert_eq!(
            select_loader(all_unstable, "1.21.4", None).unwrap().version,
            "0.17.0-beta.2"
        );

        assert!(select_loader(vec![], "1.21.4", None).is_err());
    }

    #[test]
    fn maven_coord_builds_fabric_jar_url_and_rejects_malformed() {
        const REPO: &str = "https://maven.invalid/repo";
        assert_eq!(
            installer_jar_url_from(REPO, "net.fabricmc:fabric-installer:1.1.0")
                .unwrap()
                .as_str(),
            "https://maven.invalid/repo/net/fabricmc/fabric-installer/1.1.0/fabric-installer-1.1.0.jar"
        );
        assert_eq!(
            installer_jar_url_from(REPO, "net.fabricmc:fabric-installer:1.1.0:universal")
                .unwrap()
                .as_str(),
            "https://maven.invalid/repo/net/fabricmc/fabric-installer/1.1.0/fabric-installer-1.1.0-universal.jar"
        );
        assert_eq!(
            installer_jar_url_from(REPO, "net.fabricmc:fabric-installer:1.1.0@zip")
                .unwrap()
                .as_str(),
            "https://maven.invalid/repo/net/fabricmc/fabric-installer/1.1.0/fabric-installer-1.1.0.zip"
        );
        assert_eq!(
            installer_jar_url_from(REPO, "net.fabricmc:fabric-installer:1.1.0:server@exe")
                .unwrap()
                .as_str(),
            "https://maven.invalid/repo/net/fabricmc/fabric-installer/1.1.0/fabric-installer-1.1.0-server.exe"
        );

        for bad in [
            "",
            "net.fabricmc:fabric-installer",
            "net.fabricmc:fabric-installer:1.1.0:universal:extra",
            "net.fabricmc:fabric-installer:1.1.0:",
            "net.fabricmc:fabric-installer:1.1.0@",
            ":fabric-installer:1.1.0",
            "net..fabricmc:fabric-installer:1.1.0",
            ".net.fabricmc:fabric-installer:1.1.0",
            "net.fabricmc::1.1.0",
            "net.fabricmc:fabric-installer:",
        ] {
            assert!(
                installer_jar_url_from(REPO, bad).is_err(),
                "expected Maven coordinate {bad:?} to be rejected"
            );
        }
    }
}
