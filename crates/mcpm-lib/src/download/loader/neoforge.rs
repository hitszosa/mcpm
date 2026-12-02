//! NeoForge installer version resolution from explicit `MC -> NeoForge` catalogs.
//!
//! Never infers Minecraft compatibility from NeoForge version-string prefixes or parses
//! version numbers; selection relies strictly on catalog-declared `mc_version`, `stable`,
//! and newest-first ordering.

use anyhow::{Context, Result};
use url::Url;

use super::{InstallerRelease, LoaderFamily, finalize_release};
use crate::download::{
    Downloader, Event, append_path_segments,
    catalog::NeoForgeVersionEntry,
    sources::NEOFORGE_LEGACY_MC,
};

pub(super) async fn resolve(
    downloader: &Downloader,
    mc: &str,
    requested: Option<&str>,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<InstallerRelease> {
    let official_endpoints = downloader.official();
    let official = official_endpoints.neoforge_versions_endpoint()?;
    let (entry, jar_url) = downloader
        .query_catalog_with_progress(
            official,
            |catalog| catalog.neoforge_versions(mc),
            |entries| {
                let entry = match requested {
                    Some(input) => select_requested(entries, mc, input)?,
                    None => select_latest(entries, mc)?,
                };
                let jar_url = installer_jar_url_from(
                    mc,
                    &entry.maven_coord,
                    &official_endpoints.neoforge_legacy_maven,
                    &official_endpoints.neoforge_modern_maven,
                )?;
                Ok((entry, jar_url))
            },
            progress,
        )
        .await?;

    finalize_release(
        downloader,
        LoaderFamily::NeoForge,
        entry.loader_version,
        jar_url,
        progress,
    )
    .await
}

fn select_requested(
    entries: Vec<NeoForgeVersionEntry>,
    mc: &str,
    input: &str,
) -> Result<NeoForgeVersionEntry> {
    entries
        .into_iter()
        .filter(|entry| entry.mc_version == mc)
        .find(|entry| entry.loader_version == input || entry.maven_coord == input)
        .with_context(|| format!("NeoForge version {input:?} is not available for Minecraft {mc}"))
}

fn select_latest(entries: Vec<NeoForgeVersionEntry>, mc: &str) -> Result<NeoForgeVersionEntry> {
    let mut first = None;
    for entry in entries.into_iter().filter(|entry| entry.mc_version == mc) {
        if entry.stable == Some(true) {
            return Ok(entry);
        }
        if first.is_none() {
            first = Some(entry);
        }
    }
    first.with_context(|| format!("no NeoForge versions available for Minecraft {mc}"))
}

fn installer_jar_url_from(
    mc: &str,
    maven_coord: &str,
    legacy_maven_root: &str,
    modern_maven_root: &str,
) -> Result<Url> {
    if mc == NEOFORGE_LEGACY_MC {
        append_path_segments(
            legacy_maven_root,
            &[maven_coord, &format!("forge-{maven_coord}-installer.jar")],
            "NeoForge Maven coordinate",
        )
    } else {
        append_path_segments(
            modern_maven_root,
            &[maven_coord, &format!("neoforge-{maven_coord}-installer.jar")],
            "NeoForge Maven coordinate",
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(mc: &str, loader: &str, coord: &str, stable: Option<bool>) -> NeoForgeVersionEntry {
        NeoForgeVersionEntry {
            mc_version: mc.to_owned(),
            loader_version: loader.to_owned(),
            maven_coord: coord.to_owned(),
            stable,
        }
    }

    fn modern(mc: &str, version: &str, stable: Option<bool>) -> NeoForgeVersionEntry {
        entry(mc, version, version, stable)
    }

    #[test]
    fn selects_stable_or_first_and_routes_legacy_1_20_1_to_forge_artifact() {
        let mixed_stability = vec![
            modern("1.21.10", "21.10.1", Some(true)),
            modern("1.21.1", "21.1.269-beta", Some(false)),
            modern("1.21.1", "21.1.268", Some(true)),
            modern("1.21.1", "21.1.267", Some(true)),
        ];
        assert_eq!(
            select_latest(mixed_stability, "1.21.1")
                .unwrap()
                .loader_version,
            "21.1.268"
        );

        // 26.1.2 entries (even stable) must never leak into MC 26.1 by prefix.
        let all_unstable = vec![
            modern("26.1.2", "26.1.2.130", Some(true)),
            modern("26.1", "26.1.0.19-beta", Some(false)),
            modern("26.1", "26.1.0.18-beta", None),
        ];
        assert_eq!(
            select_latest(all_unstable, "26.1").unwrap().loader_version,
            "26.1.0.19-beta"
        );
        assert!(select_latest(vec![], "1.21.1").is_err());

        let legacy = vec![
            entry("1.20.1", "47.1.106", "1.20.1-47.1.106", Some(false)),
            modern("1.20.2", "20.2.88", Some(true)),
        ];
        assert_eq!(
            select_requested(legacy.clone(), "1.20.1", "47.1.106")
                .unwrap()
                .maven_coord,
            "1.20.1-47.1.106"
        );
        assert_eq!(
            select_requested(legacy.clone(), "1.20.1", "1.20.1-47.1.106")
                .unwrap()
                .loader_version,
            "47.1.106"
        );
        assert!(select_requested(legacy, "1.20.1", "20.2.88").is_err());

        assert_eq!(
            installer_jar_url_from(
                "1.20.1",
                "1.20.1-47.1.106",
                "https://legacy.invalid/repo",
                "https://modern.invalid/repo",
            )
            .unwrap()
            .as_str(),
            "https://legacy.invalid/repo/1.20.1-47.1.106/forge-1.20.1-47.1.106-installer.jar"
        );
        assert_eq!(
            installer_jar_url_from(
                "1.21.1",
                "21.1.268",
                "https://legacy.invalid/repo",
                "https://modern.invalid/repo",
            )
            .unwrap()
            .as_str(),
            "https://modern.invalid/repo/21.1.268/neoforge-21.1.268-installer.jar"
        );
    }
}
