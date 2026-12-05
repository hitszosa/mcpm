//! Static server launch recognition for Paperclip and Leavesclip cores.

use std::path::Path;

use anyhow::{Context, Result, ensure};

use super::{
    PaperclipHostError,
    format::{
        BUILD_INFO_MEMBER, LEAVESCLIP_MODERN_MAIN, PAPERCLIP_LEGACY_MAIN, PAPERCLIP_MODERN_MAIN,
        PATCH_PROPERTIES_MEMBER, VERSIONS_LIST_MEMBER, VersionsListEntry, file_sha256_hex,
        normalize_sha256, parse_build_info, parse_patch_properties, parse_versions_list,
        validate_single_filename,
    },
};
use crate::local::{
    archive::zip::Archive,
    java::jar,
    loader::{LoaderKind, ServerLoaderIdentity},
    mc::server::ServerLaunch,
};

/// Identifies a statically parsed Paperclip/Leavesclip JAR launch for one expected brand.
///
/// Unrecognized entries or entries belonging to another brand return `Ok(None)`.
/// Malformed or conflicting metadata inside a recognized Paperclip/Leavesclip archive returns `Err`.
pub(super) fn identify(
    launch: &ServerLaunch,
    expected: LoaderKind,
) -> Result<Option<ServerLoaderIdentity>> {
    let Some(jar_path) = launch.jar() else {
        return Ok(None);
    };
    let main_class = launch.main_class();
    match main_class {
        PAPERCLIP_MODERN_MAIN => {
            if !matches!(
                expected,
                LoaderKind::Paper | LoaderKind::Purpur | LoaderKind::Folia
            ) {
                return Ok(None);
            }
            identify_modern(launch, &jar_path, main_class, expected)
        }
        LEAVESCLIP_MODERN_MAIN => {
            if expected != LoaderKind::Leaves {
                return Ok(None);
            }
            identify_modern(launch, &jar_path, main_class, expected)
        }
        PAPERCLIP_LEGACY_MAIN => {
            if !matches!(expected, LoaderKind::Paper | LoaderKind::Purpur) {
                return Ok(None);
            }
            identify_legacy(launch, &jar_path, expected)
        }
        _ => Ok(None),
    }
}

fn identify_modern(
    launch: &ServerLaunch,
    jar_path: &Path,
    main_class: &str,
    expected: LoaderKind,
) -> Result<Option<ServerLoaderIdentity>> {
    let (mut archive, entry) = (|| -> Result<_> {
        let mut archive = jar::open(jar_path)?;
        let list_bytes = archive
            .read(VERSIONS_LIST_MEMBER, Some(jar::MAX_DOCUMENT))
            .with_context(|| format!("failed to read {VERSIONS_LIST_MEMBER} in {jar_path:?}"))?
            .with_context(|| format!("missing {VERSIONS_LIST_MEMBER} in {jar_path:?}"))?;
        let entry = parse_versions_list(&list_bytes)
            .with_context(|| format!("corrupted {VERSIONS_LIST_MEMBER} in {jar_path:?}"))?;
        Ok((archive, entry))
    })()
    .map_err(|source| PaperclipHostError::Archive { source })?;

    let Some(brand) = detect_modern_brand(main_class, &entry.file_name) else {
        tracing::debug!(
            jar = ?jar_path,
            main_class,
            file_name = %entry.file_name,
            "ignoring Paperclip/Leavesclip JAR with unrecognized or mismatched brand"
        );
        return Ok(None);
    };
    if brand != expected {
        return Ok(None);
    }

    let version = resolve_modern_version(launch, jar_path, &mut archive, brand, &entry).map_err(
        |source| PaperclipHostError::ServerIdentification {
            loader: brand,
            source,
        },
    )?;
    tracing::debug!(
        loader = %brand.name(),
        minecraft_version = %entry.mc_version,
        loader_version = %version,
        "identified modern Paperclip/Leavesclip server"
    );
    Ok(Some(ServerLoaderIdentity {
        minecraft_version: entry.mc_version,
        version,
    }))
}

fn resolve_modern_version(
    launch: &ServerLaunch,
    jar_path: &Path,
    archive: &mut Archive,
    brand: LoaderKind,
    entry: &VersionsListEntry,
) -> Result<String> {
    if brand == LoaderKind::Leaves
        && let Some(bytes) = archive
            .read(BUILD_INFO_MEMBER, Some(jar::MAX_DOCUMENT))
            .with_context(|| format!("failed to read {BUILD_INFO_MEMBER} in {jar_path:?}"))?
    {
        let info = parse_build_info(&bytes)
            .with_context(|| format!("corrupted {BUILD_INFO_MEMBER} in {jar_path:?}"))?;
        ensure!(
            info.brand.eq_ignore_ascii_case("leaves"),
            "{BUILD_INFO_MEMBER} brand {:?} disagrees with Leavesclip archive {jar_path:?}",
            info.brand
        );
        ensure!(
            info.mc_version == entry.mc_version,
            "{BUILD_INFO_MEMBER} Minecraft version {:?} disagrees with {VERSIONS_LIST_MEMBER} {:?} in {jar_path:?}",
            info.mc_version,
            entry.mc_version
        );
        return Ok(info.build);
    }

    let expanded = launch.directory.join("versions").join(&entry.rel_path);
    if let Some(actual_sha256) = file_sha256_hex(&expanded)? {
        if actual_sha256 == entry.sha256 {
            let manifest = jar::manifest(&expanded).with_context(|| {
                format!("failed to read manifest of verified patched JAR {expanded:?}")
            })?;
            if let Some(version) = manifest
                .get("implementation-version")
                .map(|value| value.trim())
                .filter(|value| !value.is_empty())
            {
                return Ok(version.to_owned());
            }
        } else {
            tracing::debug!(
                path = ?expanded,
                expected = %entry.sha256,
                actual = %actual_sha256,
                "ignoring expanded patched JAR with mismatched SHA-256"
            );
        }
    }

    Ok(sha256_fingerprint(&entry.sha256))
}

fn identify_legacy(
    launch: &ServerLaunch,
    jar_path: &Path,
    expected: LoaderKind,
) -> Result<Option<ServerLoaderIdentity>> {
    let Some((mc_version, patched_hash, brand, impl_version)) = (|| -> Result<_> {
        let mut archive = jar::open(jar_path)?;
        let props_bytes = archive
            .read(PATCH_PROPERTIES_MEMBER, Some(jar::MAX_DOCUMENT))
            .with_context(|| format!("failed to read {PATCH_PROPERTIES_MEMBER} in {jar_path:?}"))?
            .with_context(|| format!("missing {PATCH_PROPERTIES_MEMBER} in {jar_path:?}"))?;
        let props = parse_patch_properties(&props_bytes)
            .with_context(|| format!("corrupted {PATCH_PROPERTIES_MEMBER} in {jar_path:?}"))?;

        let raw_version = props.get("version").with_context(|| {
            format!("missing version in {PATCH_PROPERTIES_MEMBER} of {jar_path:?}")
        })?;
        let mc_version = validate_single_filename(raw_version, "version in patch.properties")
            .with_context(|| format!("invalid {PATCH_PROPERTIES_MEMBER} in {jar_path:?}"))?;

        let raw_patched_hash = props.get("patchedHash").with_context(|| {
            format!("missing patchedHash in {PATCH_PROPERTIES_MEMBER} of {jar_path:?}")
        })?;
        let patched_hash = normalize_sha256(raw_patched_hash, "patchedHash in patch.properties")
            .with_context(|| format!("invalid {PATCH_PROPERTIES_MEMBER} in {jar_path:?}"))?;

        let patched_jar = launch
            .directory
            .join("cache")
            .join(format!("patched_{mc_version}.jar"));
        let Some(actual_sha256) = file_sha256_hex(&patched_jar)? else {
            tracing::debug!(
                jar = ?jar_path,
                expected_patched = ?patched_jar,
                "legacy Paperclip JAR has no expanded patched JAR for brand verification"
            );
            return Ok(None);
        };
        if actual_sha256 != patched_hash {
            tracing::debug!(
                path = ?patched_jar,
                expected = %patched_hash,
                actual = %actual_sha256,
                "ignoring legacy patched JAR with mismatched SHA-256"
            );
            return Ok(None);
        }

        let manifest = jar::manifest(&patched_jar).with_context(|| {
            format!("failed to read manifest of verified legacy patched JAR {patched_jar:?}")
        })?;
        let title = manifest
            .get("implementation-title")
            .map(|value| value.trim())
            .filter(|value| !value.is_empty());
        let impl_version = manifest
            .get("implementation-version")
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_owned);

        let Some(brand) = detect_legacy_brand(title, impl_version.as_deref())
            .with_context(|| format!("conflicting brand metadata in {patched_jar:?}"))?
        else {
            return Ok(None);
        };
        Ok(Some((
            mc_version.to_owned(),
            patched_hash,
            brand,
            impl_version,
        )))
    })()
    .map_err(|source| PaperclipHostError::Archive { source })?
    else {
        return Ok(None);
    };
    if brand != expected {
        return Ok(None);
    }

    let version = impl_version.unwrap_or_else(|| sha256_fingerprint(&patched_hash));
    tracing::debug!(
        loader = %brand.name(),
        minecraft_version = %mc_version,
        loader_version = %version,
        "identified legacy Paperclip server from verified patched JAR"
    );
    Ok(Some(ServerLoaderIdentity {
        minecraft_version: mc_version,
        version,
    }))
}

fn detect_modern_brand(main_class: &str, file_name: &str) -> Option<LoaderKind> {
    match main_class {
        LEAVESCLIP_MODERN_MAIN => file_name
            .starts_with("leaves-")
            .then_some(LoaderKind::Leaves),
        PAPERCLIP_MODERN_MAIN => {
            if file_name.starts_with("paper-") {
                Some(LoaderKind::Paper)
            } else if file_name.starts_with("folia-") {
                Some(LoaderKind::Folia)
            } else if file_name.starts_with("purpur-") {
                Some(LoaderKind::Purpur)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn detect_legacy_brand(
    title: Option<&str>,
    impl_version: Option<&str>,
) -> Result<Option<LoaderKind>> {
    let title_brand = title.and_then(brand_from_title);
    let version_brand = impl_version.and_then(brand_from_impl_version);
    if let (Some(from_title), Some(from_version)) = (title_brand, version_brand) {
        ensure!(
            from_title == from_version,
            "Implementation-Title declares {} while Implementation-Version declares {}",
            from_title.name(),
            from_version.name()
        );
    }
    Ok(title_brand.or(version_brand))
}

fn brand_from_title(title: &str) -> Option<LoaderKind> {
    match title.to_ascii_lowercase().as_str() {
        "paper" | "paperspigot" => Some(LoaderKind::Paper),
        "purpur" => Some(LoaderKind::Purpur),
        _ => None,
    }
}

fn brand_from_impl_version(version: &str) -> Option<LoaderKind> {
    let lower = version.to_ascii_lowercase();
    if lower.starts_with("git-paper-") || lower.starts_with("paper-") {
        Some(LoaderKind::Paper)
    } else if lower.starts_with("git-purpur-") || lower.starts_with("purpur-") {
        Some(LoaderKind::Purpur)
    } else {
        None
    }
}

fn sha256_fingerprint(sha256_lower: &str) -> String {
    format!("sha256:{}", &sha256_lower[..12])
}
