//! Shared static metadata parsing, path safety validation, and SHA-256 helpers
//! for Paperclip and Leavesclip server archives.

use std::{
    collections::HashMap,
    ffi::OsStr,
    fs::File,
    io,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};

use crate::local::mc::server::properties;

pub(super) const PAPERCLIP_MODERN_MAIN: &str = "io.papermc.paperclip.Main";
pub(super) const LEAVESCLIP_MODERN_MAIN: &str = "org.leavesmc.leavesclip.Main";
pub(super) const PAPERCLIP_LEGACY_MAIN: &str = "io.papermc.paperclip.Paperclip";

pub(super) const VERSIONS_LIST_MEMBER: &str = "META-INF/versions.list";
pub(super) const BUILD_INFO_MEMBER: &str = "META-INF/build-info";
pub(super) const DOWNLOAD_CONTEXT_MEMBER: &str = "META-INF/download-context";
pub(super) const PATCH_PROPERTIES_MEMBER: &str = "patch.properties";

/// Single parsed entry from `META-INF/versions.list`.
pub(super) struct VersionsListEntry {
    pub(super) sha256: String,
    pub(super) mc_version: String,
    pub(super) rel_path: PathBuf,
    pub(super) file_name: String,
}

/// Parses `META-INF/versions.list` (`<sha256>\t<mc_version>\t<rel_path>`).
pub(super) fn parse_versions_list(bytes: &[u8]) -> Result<VersionsListEntry> {
    let text = decode_utf8(bytes, VERSIONS_LIST_MEMBER)?;
    let line = single_non_empty_line(text, VERSIONS_LIST_MEMBER)?;
    let fields: Vec<&str> = line.split('\t').collect();
    ensure!(
        fields.len() == 3,
        "invalid {VERSIONS_LIST_MEMBER}: expected 3 tab-separated fields, got {}",
        fields.len()
    );
    let sha256 = normalize_sha256(fields[0], "SHA-256 in META-INF/versions.list")?;
    let mc_version = fields[1];
    ensure!(
        !mc_version.is_empty() && mc_version == mc_version.trim(),
        "invalid Minecraft version {mc_version:?} in {VERSIONS_LIST_MEMBER}"
    );
    let (rel_path, file_name) =
        validate_relative_path(fields[2], "relative path in META-INF/versions.list")?;
    Ok(VersionsListEntry {
        sha256,
        mc_version: mc_version.to_owned(),
        rel_path,
        file_name,
    })
}

/// Single parsed entry from Leaves `META-INF/build-info`.
pub(super) struct BuildInfo {
    pub(super) brand: String,
    pub(super) mc_version: String,
    pub(super) build: String,
}

/// Parses Leaves `META-INF/build-info` (`<brand>\t<mc_version>\t<build>`).
pub(super) fn parse_build_info(bytes: &[u8]) -> Result<BuildInfo> {
    let text = decode_utf8(bytes, BUILD_INFO_MEMBER)?;
    let line = single_non_empty_line(text, BUILD_INFO_MEMBER)?;
    let fields: Vec<&str> = line.split('\t').collect();
    ensure!(
        fields.len() == 3,
        "invalid {BUILD_INFO_MEMBER}: expected 3 tab-separated fields, got {}",
        fields.len()
    );
    for (label, value) in [
        ("brand", fields[0]),
        ("Minecraft version", fields[1]),
        ("build", fields[2]),
    ] {
        ensure!(
            !value.is_empty() && value == value.trim(),
            "invalid {label} {value:?} in {BUILD_INFO_MEMBER}"
        );
    }
    Ok(BuildInfo {
        brand: fields[0].to_owned(),
        mc_version: fields[1].to_owned(),
        build: fields[2].to_owned(),
    })
}

/// Single parsed entry from `META-INF/download-context`.
pub(super) struct DownloadContext {
    pub(super) sha256: String,
    pub(super) upstream_url: Option<String>,
    pub(super) filename: String,
}

/// Parses `META-INF/download-context` (`<sha256>\t<url>\t<filename>`).
pub(super) fn parse_download_context(bytes: &[u8]) -> Result<DownloadContext> {
    let text = decode_utf8(bytes, DOWNLOAD_CONTEXT_MEMBER)?;
    let line = single_non_empty_line(text, DOWNLOAD_CONTEXT_MEMBER)?;
    let fields: Vec<&str> = line.split('\t').collect();
    ensure!(
        fields.len() == 3,
        "invalid {DOWNLOAD_CONTEXT_MEMBER}: expected 3 tab-separated fields, got {}",
        fields.len()
    );
    let sha256 = normalize_sha256(fields[0], "SHA-256 in META-INF/download-context")?;
    let url = fields[1].trim();
    let upstream_url = (!url.is_empty()).then(|| url.to_owned());
    let filename = validate_single_filename(fields[2], "filename in META-INF/download-context")?;
    Ok(DownloadContext {
        sha256,
        upstream_url,
        filename: filename.to_owned(),
    })
}

/// Parses legacy Paperclip `patch.properties` using the shared Java Properties codec.
pub(super) fn parse_patch_properties(bytes: &[u8]) -> Result<HashMap<String, String>> {
    properties::parse_bytes(bytes).with_context(|| format!("failed to parse {PATCH_PROPERTIES_MEMBER}"))
}

/// Validates a 64-character ASCII hexadecimal SHA-256 digest and normalizes it to lowercase.
pub(super) fn normalize_sha256(raw: &str, field: &str) -> Result<String> {
    ensure!(
        raw.len() == 64 && raw.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "invalid {field}: expected 64 hex characters, got {raw:?}"
    );
    Ok(raw.to_ascii_lowercase())
}

/// Validates a single safe filename component with no path separators, traversal, or drive prefixes.
pub(super) fn validate_single_filename<'a>(raw: &'a str, field: &str) -> Result<&'a str> {
    ensure!(
        !raw.is_empty() && raw == raw.trim(),
        "invalid {field}: filename must be non-empty without surrounding whitespace, got {raw:?}"
    );
    ensure!(
        raw != "."
            && raw != ".."
            && !raw.contains(['/', '\\', '\0', ':'])
            && !raw.chars().any(char::is_control),
        "unsafe {field}: {raw:?} is not a single filename component"
    );
    let mut components = Path::new(raw).components();
    ensure!(
        matches!(components.next(), Some(Component::Normal(part)) if part == OsStr::new(raw))
            && components.next().is_none(),
        "unsafe {field}: {raw:?} is not a single filename component"
    );
    Ok(raw)
}

/// Validates a clean `/`-separated relative path and returns `(path, final_file_name)`.
pub(super) fn validate_relative_path(raw: &str, field: &str) -> Result<(PathBuf, String)> {
    ensure!(
        !raw.is_empty() && raw == raw.trim(),
        "invalid {field}: path must be non-empty without surrounding whitespace, got {raw:?}"
    );
    ensure!(
        !raw.starts_with('/') && !raw.ends_with('/') && !raw.contains(['\\', '\0', ':']),
        "unsafe {field}: {raw:?} must be a clean relative path"
    );
    let mut path = PathBuf::new();
    let mut last_segment = "";
    for segment in raw.split('/') {
        let valid = validate_single_filename(segment, field)?;
        path.push(valid);
        last_segment = valid;
    }
    ensure!(
        !last_segment.is_empty(),
        "invalid {field}: missing file name in {raw:?}"
    );
    Ok((path, last_segment.to_owned()))
}

/// Computes the lowercase hex SHA-256 of a regular file, returning `Ok(None)` when absent or non-file.
pub(super) fn file_sha256_hex(path: &Path) -> Result<Option<String>> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error).with_context(|| format!("failed to open {path:?} for SHA-256 check"));
        }
    };
    let metadata = file
        .metadata()
        .with_context(|| format!("failed to inspect {path:?}"))?;
    if !metadata.is_file() {
        return Ok(None);
    }
    let mut hasher = Sha256::new();
    io::copy(&mut file, &mut hasher)
        .with_context(|| format!("failed to compute SHA-256 for {path:?}"))?;
    Ok(Some(format!("{:x}", hasher.finalize())))
}

fn decode_utf8<'a>(bytes: &'a [u8], member: &str) -> Result<&'a str> {
    let text = std::str::from_utf8(bytes)
        .with_context(|| format!("invalid UTF-8 in {member}"))?;
    Ok(text.trim_start_matches('\u{feff}'))
}

fn single_non_empty_line<'a>(text: &'a str, member: &str) -> Result<&'a str> {
    let mut rows = text.lines().filter(|line| !line.trim().is_empty());
    let first = rows
        .next()
        .with_context(|| format!("{member} is empty"))?;
    ensure!(
        rows.next().is_none(),
        "ambiguous {member}: expected exactly one non-empty line"
    );
    Ok(first)
}
