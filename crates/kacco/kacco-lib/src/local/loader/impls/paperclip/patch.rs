//! Static extraction of Paperclip/Leavesclip vanilla patch cache targets.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use super::format::{
    DOWNLOAD_CONTEXT_MEMBER, PATCH_PROPERTIES_MEMBER, normalize_sha256, parse_download_context,
    parse_patch_properties, validate_single_filename,
};
use crate::local::java::jar;

// region: inspect_vanilla_patch_target

/// Statically inspects a Paperclip or Leavesclip core JAR for the upstream vanilla server
/// JAR expected in the server's `cache/` directory.
///
/// Supports modern `META-INF/download-context` and legacy `patch.properties` without
/// executing Java or performing network I/O. Returns `Ok(None)` when neither declaration
/// is present.
pub fn inspect_vanilla_patch_target(jar_path: &Path) -> Result<Option<VanillaPatchTarget>> {
    let mut archive = jar::open(jar_path)?;

    if let Some(bytes) = archive
        .read(DOWNLOAD_CONTEXT_MEMBER, Some(jar::MAX_DOCUMENT))
        .with_context(|| format!("failed to read {DOWNLOAD_CONTEXT_MEMBER} in {jar_path:?}"))?
    {
        let context = parse_download_context(&bytes)
            .with_context(|| format!("corrupted {DOWNLOAD_CONTEXT_MEMBER} in {jar_path:?}"))?;
        let target = VanillaPatchTarget {
            cache_relative_path: PathBuf::from("cache").join(context.filename),
            sha256: context.sha256,
            upstream_url: context.upstream_url,
        };
        tracing::debug!(
            jar = ?jar_path,
            cache_path = ?target.cache_relative_path,
            "extracted modern Paperclip vanilla patch target"
        );
        return Ok(Some(target));
    }

    if let Some(bytes) = archive
        .read(PATCH_PROPERTIES_MEMBER, Some(jar::MAX_DOCUMENT))
        .with_context(|| format!("failed to read {PATCH_PROPERTIES_MEMBER} in {jar_path:?}"))?
    {
        let props = parse_patch_properties(&bytes)
            .with_context(|| format!("corrupted {PATCH_PROPERTIES_MEMBER} in {jar_path:?}"))?;
        let raw_hash = props.get("originalHash").with_context(|| {
            format!("missing originalHash in {PATCH_PROPERTIES_MEMBER} of {jar_path:?}")
        })?;
        let sha256 = normalize_sha256(raw_hash, "originalHash in patch.properties")
            .with_context(|| format!("invalid {PATCH_PROPERTIES_MEMBER} in {jar_path:?}"))?;
        let raw_version = props.get("version").with_context(|| {
            format!("missing version in {PATCH_PROPERTIES_MEMBER} of {jar_path:?}")
        })?;
        let version = validate_single_filename(raw_version, "version in patch.properties")
            .with_context(|| format!("invalid {PATCH_PROPERTIES_MEMBER} in {jar_path:?}"))?;
        let upstream_url = props
            .get("sourceUrl")
            .map(|value| value.trim())
            .filter(|value| !value.is_empty())
            .map(str::to_owned);
        let target = VanillaPatchTarget {
            cache_relative_path: PathBuf::from("cache").join(format!("mojang_{version}.jar")),
            sha256,
            upstream_url,
        };
        tracing::debug!(
            jar = ?jar_path,
            cache_path = ?target.cache_relative_path,
            "extracted legacy Paperclip vanilla patch target"
        );
        return Ok(Some(target));
    }

    Ok(None)
}

/// Vanilla server JAR expected by Paperclip/Leavesclip in the server working directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VanillaPatchTarget {
    /// Clean relative path under the server working directory (for example `cache/mojang_1.21.4.jar`).
    pub cache_relative_path: PathBuf,
    /// Lowercase 64-character hexadecimal SHA-256 digest of the expected vanilla server JAR.
    pub sha256: String,
    /// Optional upstream download URL declared by Paperclip/Leavesclip.
    pub upstream_url: Option<String>,
}

// endregion
