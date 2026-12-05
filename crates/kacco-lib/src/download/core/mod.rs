//! Single-JAR Minecraft server core resolution and checksum-verified downloads.
//!
//! Resolves Paper, Purpur, Folia, and Leaves builds through their official upstream
//! APIs (or configured mirrors/catalog overrides), fixes the exact Minecraft version,
//! build identifier, official artifact URL, and upstream digest into a [`CoreRelease`],
//! and downloads through [`Downloader`] without reselecting across source fallbacks.

use std::{fmt, path::Path, str::FromStr};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use url::Url;

use super::{
    Checksum, ChecksumAlgorithm, DownloadOutcome, DownloadRequest, Downloader, Event,
    catalog::CoreVersionList, is_valid_segment,
};
use crate::local::codec::Codec;

pub(crate) mod leaves;
pub(crate) mod papermc;
pub(crate) mod purpur;

/// Supported single-JAR server cores whose releases can be resolved and downloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CoreKind {
    Paper,
    Purpur,
    Folia,
    Leaves,
}

impl CoreKind {
    /// All supported server cores in canonical order.
    pub const ALL: &'static [Self] = &[Self::Paper, Self::Purpur, Self::Folia, Self::Leaves];

    /// Stable lowercase identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Paper => "paper",
            Self::Purpur => "purpur",
            Self::Folia => "folia",
            Self::Leaves => "leaves",
        }
    }

    /// Human-readable display name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Paper => "Paper",
            Self::Purpur => "Purpur",
            Self::Folia => "Folia",
            Self::Leaves => "Leaves",
        }
    }
}

impl fmt::Display for CoreKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CoreKind {
    type Err = ParseCoreKindError;

    fn from_str(input: &str) -> std::result::Result<Self, Self::Err> {
        match input {
            "paper" => Ok(Self::Paper),
            "purpur" => Ok(Self::Purpur),
            "folia" => Ok(Self::Folia),
            "leaves" => Ok(Self::Leaves),
            other => Err(ParseCoreKindError {
                value: other.to_owned(),
            }),
        }
    }
}

impl From<CoreKind> for crate::local::loader::LoaderKind {
    fn from(kind: CoreKind) -> Self {
        match kind {
            CoreKind::Paper => Self::Paper,
            CoreKind::Purpur => Self::Purpur,
            CoreKind::Folia => Self::Folia,
            CoreKind::Leaves => Self::Leaves,
        }
    }
}

/// Error returned when a string does not match a supported [`CoreKind`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("unknown server core {value:?}; expected paper, purpur, folia, or leaves")]
pub struct ParseCoreKindError {
    pub value: String,
}

/// Fixed, checksum-verified server core artifact.
///
/// Once resolved, downloading across mirror fallbacks always fetches the same
/// official artifact URL and verifies the same upstream digest without querying
/// upstream catalogs again.
#[derive(Debug, Clone)]
pub struct CoreRelease {
    kind: CoreKind,
    minecraft_version: String,
    build: String,
    channel: Option<String>,
    filename: String,
    request: DownloadRequest,
}

impl CoreRelease {
    pub(super) fn new(
        kind: CoreKind,
        minecraft_version: String,
        build: String,
        channel: Option<String>,
        filename: String,
        request: DownloadRequest,
    ) -> Result<Self> {
        ensure!(
            !minecraft_version.is_empty() && is_valid_segment(&minecraft_version),
            "invalid Minecraft version for {}: {minecraft_version:?}",
            kind.name()
        );
        ensure!(
            !build.is_empty() && is_valid_segment(&build),
            "invalid build identifier for {}: {build:?}",
            kind.name()
        );
        ensure!(
            is_safe_core_filename(&filename),
            "invalid download filename for {}: {filename:?}",
            kind.name()
        );
        ensure!(
            !request.checksums().is_empty(),
            "{} release must declare an upstream checksum",
            kind.name()
        );
        ensure!(
            kind == CoreKind::Purpur
                || request
                    .checksums()
                    .iter()
                    .all(|checksum| checksum.algorithm() != ChecksumAlgorithm::Md5),
            "MD5 checksums are only permitted for Purpur releases, not {}",
            kind.name()
        );
        Ok(Self {
            kind,
            minecraft_version,
            build,
            channel,
            filename,
            request,
        })
    }

    pub fn kind(&self) -> CoreKind {
        self.kind
    }

    pub fn minecraft_version(&self) -> &str {
        &self.minecraft_version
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

    pub fn checksum(&self) -> &Checksum {
        &self.request.checksums()[0]
    }

    pub fn size(&self) -> Option<u64> {
        self.request.size()
    }

    pub fn request(&self) -> &DownloadRequest {
        &self.request
    }

    /// Downloads and verifies this server core JAR to an absent destination.
    pub async fn download_to(
        &self,
        downloader: &Downloader,
        destination: &Path,
    ) -> Result<DownloadOutcome> {
        self.download_to_with_progress(downloader, destination, &|_| Ok(()))
            .await
    }

    /// Downloads the fixed server core JAR while reporting transfer progress.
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
                    "failed to download {} {} (build {})",
                    self.kind.name(),
                    self.minecraft_version,
                    self.build
                )
            })
    }
}

/// Sole transport codec for an already resolved core artifact, preserving the exact digest.
impl Codec for CoreRelease {
    fn encode(&self) -> Result<Vec<u8>> {
        let checksum = self.checksum();
        Ok(serde_json::to_vec(&ResolvedCoreWire {
            kind: self.kind,
            minecraft_version: self.minecraft_version.clone(),
            build: self.build.clone(),
            channel: self.channel.clone(),
            filename: self.filename.clone(),
            url: self.request.url().clone(),
            size: self.request.size(),
            checksum_algorithm: WireChecksumAlgorithm::from(checksum.algorithm()),
            checksum: checksum.value().to_owned(),
        })?)
    }

    fn decode(bytes: &[u8]) -> Result<Self> {
        let wire: ResolvedCoreWire =
            serde_json::from_slice(bytes).context("invalid resolved server core artifact")?;
        let checksum = Checksum::new(wire.checksum_algorithm.into(), &wire.checksum)?;
        let request = DownloadRequest::new(wire.url, wire.size, vec![checksum])?;
        Self::new(
            wire.kind,
            wire.minecraft_version,
            wire.build,
            wire.channel,
            wire.filename,
            request,
        )
    }
}

/// Builds a SHA-256-verified [`DownloadRequest`] for a Paperclip vanilla patch cache target,
/// normalizing its upstream URL through [`Downloader::original_url`] so configured mirrors apply.
///
/// Returns `Ok(None)` when the patch target did not embed an upstream URL.
pub fn vanilla_patch_request(
    downloader: &Downloader,
    patch_target: &crate::local::loader::impls::paperclip::VanillaPatchTarget,
) -> Result<Option<DownloadRequest>> {
    let Some(raw_url) = patch_target.upstream_url.as_deref() else {
        return Ok(None);
    };
    let parsed = Url::parse(raw_url)
        .with_context(|| format!("invalid Paperclip vanilla URL {raw_url:?}"))?;
    let url = downloader.original_url(&parsed)?;
    let checksum = Checksum::new(ChecksumAlgorithm::Sha256, &patch_target.sha256)?;
    Ok(Some(DownloadRequest::new(url, None, vec![checksum])?))
}

/// Resolves a server core release without emitting progress events.
///
/// Passing `None` or `Some("latest")` for `minecraft_version` selects the newest
/// non-prerelease Minecraft version published by that core. Passing `None` or
/// `Some("latest")` for `build` selects the highest build according to the core's
/// channel preference.
pub async fn resolve(
    downloader: &Downloader,
    kind: CoreKind,
    minecraft_version: Option<&str>,
    build: Option<&str>,
) -> Result<CoreRelease> {
    resolve_with_progress(downloader, kind, minecraft_version, build, &|_| Ok(())).await
}

/// Resolves a server core release while reporting catalog lookup progress events.
pub async fn resolve_with_progress(
    downloader: &Downloader,
    kind: CoreKind,
    minecraft_version: Option<&str>,
    build: Option<&str>,
    progress: &(impl Fn(Event<'_>) -> Result<()> + ?Sized),
) -> Result<CoreRelease> {
    let requested_mc = parse_requested_version(kind, minecraft_version)?;
    let requested_build = parse_requested_build(kind, build)?;

    match kind {
        CoreKind::Paper | CoreKind::Folia => {
            papermc::resolve(downloader, kind, requested_mc, requested_build, progress).await
        }
        CoreKind::Purpur => {
            purpur::resolve(downloader, requested_mc, requested_build, progress).await
        }
        CoreKind::Leaves => {
            leaves::resolve(downloader, requested_mc, requested_build, progress).await
        }
    }
    .with_context(|| match (minecraft_version, build) {
        (Some(mc), Some(build)) => format!(
            "failed to resolve {} build {build} for Minecraft {mc}",
            kind.name()
        ),
        (Some(mc), None) => format!("failed to resolve {} for Minecraft {mc}", kind.name()),
        (None, Some(build)) => format!("failed to resolve {} build {build}", kind.name()),
        (None, None) => format!("failed to resolve latest {}", kind.name()),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RequestedVersion<'a> {
    Latest,
    Exact(&'a str),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RequestedBuild {
    Latest,
    Exact(u64),
}

fn parse_requested_version<'a>(
    kind: CoreKind,
    input: Option<&'a str>,
) -> Result<RequestedVersion<'a>> {
    match input {
        None | Some("latest") => Ok(RequestedVersion::Latest),
        Some("latest-snapshot") => bail!(
            "{} does not support \"latest-snapshot\"; specify a release version or \"latest\"",
            kind.name()
        ),
        Some(raw) => {
            ensure!(!raw.is_empty(), "Minecraft version is empty");
            ensure!(is_valid_segment(raw), "invalid Minecraft version: {raw:?}");
            Ok(RequestedVersion::Exact(raw))
        }
    }
}

fn parse_requested_build(kind: CoreKind, input: Option<&str>) -> Result<RequestedBuild> {
    match input {
        None | Some("latest") => Ok(RequestedBuild::Latest),
        Some(raw) => Ok(RequestedBuild::Exact(parse_build_number(kind, raw)?)),
    }
}

fn parse_build_number(kind: CoreKind, raw: &str) -> Result<u64> {
    ensure!(!raw.is_empty(), "{} build number is empty", kind.name());
    ensure!(
        raw.bytes().all(|byte| byte.is_ascii_digit()),
        "invalid {} build number {raw:?}; expected a positive integer",
        kind.name()
    );
    let build = raw
        .parse::<u64>()
        .with_context(|| format!("invalid {} build number {raw:?}", kind.name()))?;
    ensure!(
        build > 0,
        "invalid {} build number {raw:?}; expected a positive integer",
        kind.name()
    );
    Ok(build)
}

/// Maximum newest-first release MC versions probed when resolving `latest` to find a stable build.
pub(super) const MAX_LATEST_PROBE_VERSIONS: usize = 6;

pub(super) fn is_safe_core_filename(filename: &str) -> bool {
    is_valid_segment(filename) && !filename.contains(':') && !filename.chars().any(char::is_control)
}

/// Returns whether a Minecraft version string represents a dot-separated numeric release
/// (for example `1.21.4` or `26.3`), rejecting both hyphenated prereleases (`26.4-rc-1`)
/// and traditional weekly snapshots (`24w45a`).
pub(super) fn is_release_mc_version(version: &str) -> bool {
    let mut count = 0usize;
    for part in version.split('.') {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return false;
        }
        count += 1;
    }
    count >= 2
}

/// Returns ordered newest-first candidate Minecraft versions for `latest` resolution:
/// explicit `current` (when present), followed by all valid numeric release versions,
/// falling back to the first valid version only when all published versions are prereleases.
pub(super) fn candidate_latest_mc_versions(
    kind: CoreKind,
    list: &CoreVersionList,
) -> Result<Vec<String>> {
    let mut candidates = Vec::new();
    let mut push_unique = |version: String| {
        if !candidates.contains(&version) {
            candidates.push(version);
        }
    };
    if let Some(current) = list.current.as_deref().filter(|value| !value.is_empty()) {
        ensure!(
            is_valid_segment(current),
            "invalid Minecraft version {current:?} in {} catalog",
            kind.name()
        );
        push_unique(current.to_owned());
    }

    let mut prerelease_fallback = None;
    for version in &list.versions {
        if !is_valid_segment(version) {
            continue;
        }
        if is_release_mc_version(version) {
            push_unique(version.clone());
        } else if prerelease_fallback.is_none() {
            prerelease_fallback = Some(version.clone());
        }
    }

    if candidates.is_empty()
        && let Some(fallback) = prerelease_fallback
    {
        candidates.push(fallback);
    }

    ensure!(
        !candidates.is_empty(),
        "no Minecraft versions available for {}",
        kind.name()
    );
    Ok(candidates)
}

/// Selects the top candidate Minecraft version from a newest-first [`CoreVersionList`].
pub(super) fn select_latest_mc_version(kind: CoreKind, list: &CoreVersionList) -> Result<String> {
    Ok(candidate_latest_mc_versions(kind, list)?
        .into_iter()
        .next()
        .expect("candidate list is nonempty"))
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ResolvedCoreWire {
    kind: CoreKind,
    minecraft_version: String,
    build: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
    filename: String,
    url: Url,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
    checksum_algorithm: WireChecksumAlgorithm,
    checksum: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum WireChecksumAlgorithm {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

impl From<ChecksumAlgorithm> for WireChecksumAlgorithm {
    fn from(algorithm: ChecksumAlgorithm) -> Self {
        match algorithm {
            ChecksumAlgorithm::Md5 => Self::Md5,
            ChecksumAlgorithm::Sha1 => Self::Sha1,
            ChecksumAlgorithm::Sha256 => Self::Sha256,
            ChecksumAlgorithm::Sha512 => Self::Sha512,
        }
    }
}

impl From<WireChecksumAlgorithm> for ChecksumAlgorithm {
    fn from(algorithm: WireChecksumAlgorithm) -> Self {
        match algorithm {
            WireChecksumAlgorithm::Md5 => Self::Md5,
            WireChecksumAlgorithm::Sha1 => Self::Sha1,
            WireChecksumAlgorithm::Sha256 => Self::Sha256,
            WireChecksumAlgorithm::Sha512 => Self::Sha512,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requested_version_and_build_reject_path_traversal_special_chars_and_snapshots() {
        assert_eq!(
            parse_requested_version(CoreKind::Paper, None).unwrap(),
            RequestedVersion::Latest
        );
        assert_eq!(
            parse_requested_version(CoreKind::Paper, Some("latest")).unwrap(),
            RequestedVersion::Latest
        );
        assert_eq!(
            parse_requested_version(CoreKind::Paper, Some("1.21.4")).unwrap(),
            RequestedVersion::Exact("1.21.4")
        );
        assert!(parse_requested_version(CoreKind::Paper, Some("latest-snapshot")).is_err());

        for bad in [
            "",
            " ",
            " 1.21.4",
            ".",
            "..",
            "../1.21.4",
            "1.21/4",
            "1.21\\4",
            "1.21?foo=1",
            "1.21#frag",
        ] {
            assert!(
                parse_requested_version(CoreKind::Paper, Some(bad)).is_err(),
                "expected Minecraft version {bad:?} to be rejected"
            );
        }

        assert_eq!(
            parse_requested_build(CoreKind::Paper, None).unwrap(),
            RequestedBuild::Latest
        );
        assert_eq!(
            parse_requested_build(CoreKind::Paper, Some("latest")).unwrap(),
            RequestedBuild::Latest
        );
        assert_eq!(
            parse_requested_build(CoreKind::Paper, Some("212")).unwrap(),
            RequestedBuild::Exact(212)
        );
        for bad in [
            "", "0", "-1", "+1", " 212", "212/1", "../1", "212?a", "212#b", "abc",
        ] {
            assert!(
                parse_requested_build(CoreKind::Paper, Some(bad)).is_err(),
                "expected build {bad:?} to be rejected"
            );
        }
    }

    #[test]
    fn core_release_codec_round_trips_and_rejects_unsafe_filename() {
        let md5 = "e3832b46efa4a2a56d31bc7ce26df6f0";
        let request = DownloadRequest::new(
            Url::parse("https://api.purpurmc.org/v2/purpur/1.21.4/2416/download").unwrap(),
            None,
            vec![Checksum::new(ChecksumAlgorithm::Md5, md5).unwrap()],
        )
        .unwrap();
        let release = CoreRelease::new(
            CoreKind::Purpur,
            "1.21.4".into(),
            "2416".into(),
            None,
            "purpur-1.21.4-2416.jar".into(),
            request,
        )
        .unwrap();

        let decoded = CoreRelease::decode(&release.encode().unwrap()).unwrap();
        assert_eq!(decoded.kind(), CoreKind::Purpur);
        assert_eq!(decoded.minecraft_version(), "1.21.4");
        assert_eq!(decoded.build(), "2416");
        assert_eq!(decoded.channel(), None);
        assert_eq!(decoded.filename(), "purpur-1.21.4-2416.jar");
        assert_eq!(decoded.checksum().algorithm(), ChecksumAlgorithm::Md5);
        assert_eq!(decoded.checksum().value(), md5);

        let bad_wire = br#"{
            "kind": "leaves",
            "minecraft_version": "1.21.4",
            "build": "82",
            "filename": "../evil.jar",
            "url": "https://api.leavesmc.org/v2/projects/leaves/versions/1.21.4/builds/82/downloads/leaves.jar",
            "checksum_algorithm": "sha256",
            "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        }"#;
        assert!(CoreRelease::decode(bad_wire).is_err());

        let colon_wire = br#"{
            "kind": "paper",
            "minecraft_version": "1.21.4",
            "build": "212",
            "filename": "C:paper.jar",
            "url": "https://fill-data.papermc.io/v1/objects/212/paper.jar",
            "checksum_algorithm": "sha256",
            "checksum": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        }"#;
        assert!(CoreRelease::decode(colon_wire).is_err());

        let non_purpur_md5_wire = br#"{
            "kind": "paper",
            "minecraft_version": "1.21.4",
            "build": "212",
            "filename": "paper-1.21.4-212.jar",
            "url": "https://fill-data.papermc.io/v1/objects/212/paper.jar",
            "checksum_algorithm": "md5",
            "checksum": "e3832b46efa4a2a56d31bc7ce26df6f0"
        }"#;
        assert!(CoreRelease::decode(non_purpur_md5_wire).is_err());
    }

    #[test]
    fn candidate_latest_versions_skips_weekly_snapshots_and_prereleases() {
        let list = CoreVersionList {
            current: None,
            versions: vec![
                "24w45a".into(),
                "26.4-rc-1".into(),
                "1.21.5-pre1".into(),
                "1.21.4".into(),
                "1.21.3".into(),
            ],
        };
        assert_eq!(
            candidate_latest_mc_versions(CoreKind::Paper, &list).unwrap(),
            vec!["1.21.4", "1.21.3"]
        );
    }

    #[test]
    fn quiet_core_apis_are_send() {
        fn assert_send(_: impl Send) {}
        fn check(downloader: &Downloader, release: &CoreRelease, destination: &Path) {
            assert_send(resolve(downloader, CoreKind::Paper, Some("1.21.4"), None));
            assert_send(release.download_to(downloader, destination));
        }
        let _ = check;
    }
}
