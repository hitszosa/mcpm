//! Installable remote files, dependency targets, and filtered file pagination.

use crate::download::{Checksum, ChecksumAlgorithm, DownloadRequest};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use url::Url;

use super::{ProjectRef, SourceId};

/// An installable file identified by a publication in its project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFile {
    pub reference: FileRef,
    pub name: String,
    /// Author-declared mod version; never inferred from names or filenames.
    pub version: Option<String>,
    pub release_type: ReleaseType,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    pub filename: String,
    pub size: u64,
    /// Some sources or authors do not expose direct downloads.
    pub download_url: Option<Url>,
    pub hashes: Vec<FileHash>,
    pub dependencies: Vec<FileDependency>,
}

/// Validates that `name` is a single safe filename component without traversal or path separators.
pub fn validate_safe_filename(name: &str) -> Result<&str, ProjectFileDownloadError> {
    let valid = !name.is_empty()
        && name != "."
        && name != ".."
        && !name
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '/' | '\\' | ':' | '\0'));
    if !valid {
        return Err(ProjectFileDownloadError::UnsafeFilename {
            filename: name.to_owned(),
        });
    }
    Ok(name)
}

impl ProjectFile {
    /// Validates that the provider-declared filename is a single safe path component.
    pub fn safe_filename(&self) -> Result<&str, ProjectFileDownloadError> {
        validate_safe_filename(&self.filename)
    }

    /// Converts this remote publication into a verified download request.
    ///
    /// Rejects files without a direct download URL or without any supported strong checksum
    /// (`SHA-1` or `SHA-512`; `MD5` is ignored).
    pub fn download_request(&self) -> Result<DownloadRequest> {
        let url = self.download_url.clone().ok_or_else(|| {
            ProjectFileDownloadError::DownloadUnavailable {
                source_id: self.reference.project.source.0.clone(),
                project: self.reference.project.id.0.clone(),
                file: self.reference.id.0.clone(),
                filename: self.filename.clone(),
            }
        })?;
        let mut checksums = Vec::new();
        for hash in &self.hashes {
            match hash {
                FileHash::Sha1(value) => {
                    checksums.push(Checksum::new(ChecksumAlgorithm::Sha1, value)?);
                }
                FileHash::Sha512(value) => {
                    checksums.push(Checksum::new(ChecksumAlgorithm::Sha512, value)?);
                }
                FileHash::Md5(_) => {}
            }
        }
        if checksums.is_empty() {
            return Err(ProjectFileDownloadError::MissingChecksum {
                source_id: self.reference.project.source.0.clone(),
                project: self.reference.project.id.0.clone(),
                file: self.reference.id.0.clone(),
                filename: self.filename.clone(),
            }
            .into());
        }
        DownloadRequest::new(url, Some(self.size), checksums)
    }
}

/// Errors produced when converting a remote [`ProjectFile`] into a verified local download.
#[derive(Debug, thiserror::Error)]
pub enum ProjectFileDownloadError {
    #[error("filename {filename:?} is not a safe single filename")]
    UnsafeFilename { filename: String },
    #[error(
        "direct download URL is unavailable for {source_id} project {project} file {file} ({filename})"
    )]
    DownloadUnavailable {
        source_id: String,
        project: String,
        file: String,
        filename: String,
    },
    #[error(
        "no supported SHA-1 or SHA-512 checksum was provided for {source_id} project {project} file {file} ({filename})"
    )]
    MissingChecksum {
        source_id: String,
        project: String,
        file: String,
        filename: String,
    },
}

/// Source-native publication ID: Modrinth Version ID or CurseForge File ID.
/// This is not necessarily an identifier of a physical file on the provider.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct FileId(pub String);

/// A file publication qualified by its owning project and configured source.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileRef {
    pub project: ProjectRef,
    pub id: FileId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReleaseType {
    Release,
    Beta,
    Alpha,
    Unknown,
}

/// Hex-encoded checksums of the downloadable file, not provider fingerprints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "algorithm", content = "value", rename_all = "snake_case")]
pub enum FileHash {
    Sha1(String),
    Sha512(String),
    Md5(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDependency {
    pub target: DependencyTarget,
    pub kind: DependencyKind,
}

/// Dependency declarations do not imply a version range or proven compatibility.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DependencyTarget {
    Project(ProjectRef),
    File(FileRef),
    /// A filename-only declaration that cannot be resolved to a project.
    Filename(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DependencyKind {
    Required,
    Optional,
    Incompatible,
    Embedded,
    Tool,
    Include,
}

/// AND-combined fields, OR within each list, applied before pagination; newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileQuery {
    /// Exact author-declared mod version; `None` means unrestricted.
    /// Sources that do not expose structured mod versions must report an error.
    #[serde(default)]
    pub version: Option<String>,
    /// Match any listed Minecraft version; empty means unrestricted.
    pub game_versions: Vec<String>,
    /// Match any of these loaders; empty means no loader filter.
    pub loaders: Vec<String>,
    pub release_type: Option<ReleaseType>,
    pub offset: u64,
    /// Must be positive. Sources may impose an upper bound.
    pub limit: u32,
}

impl Default for FileQuery {
    fn default() -> Self {
        Self {
            version: None,
            game_versions: Vec::new(),
            loaders: Vec::new(),
            release_type: None,
            offset: 0,
            limit: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FilePage {
    pub files: Vec<ProjectFile>,
    pub offset: u64,
    /// Count of matching publications, when reported or computed by the source.
    pub total: Option<u64>,
}

/// A verified local-file match. The reference identifies its publication;
/// for Additional files, get_file(reference) returns a different primary file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileMatch {
    pub reference: FileRef,
    pub filename: String,
    pub size: u64,
    pub hashes: Vec<FileHash>,
    pub role: MatchedFileRole,
}

impl FileMatch {
    /// Rebinds a cached platform reference to a configured source for subsequent API calls.
    pub fn for_source(&self, id: &SourceId, cache_id: &SourceId) -> Option<Self> {
        if self.reference.project.source != *cache_id {
            return None;
        }
        let mut file = self.clone();
        file.reference.project.source = id.clone();
        Some(file)
    }

    /// Converts a trusted configured-source result to its shared persistent namespace.
    pub fn for_cache(&self, id: &SourceId, cache_id: &SourceId) -> anyhow::Result<Self> {
        anyhow::ensure!(
            self.reference.project.source == *id,
            "source match belongs to another configured source"
        );
        let mut file = self.clone();
        file.reference.project.source = cache_id.clone();
        Ok(file)
    }

    /// Checks a provider match against the exact file summary used for the lookup.
    /// A matching SHA-1 digest and file size are required.
    pub fn validate(&self, summary: &super::FileSummary) -> anyhow::Result<()> {
        use anyhow::ensure;
        summary.validate()?;
        ensure!(
            !self.reference.project.source.0.is_empty()
                && !self.reference.project.id.0.is_empty()
                && !self.reference.id.0.is_empty()
                && !self.filename.is_empty(),
            "incomplete source file match"
        );
        ensure!(self.size == summary.size, "source file match size mismatch");
        let mut sha1 = false;
        for hash in &self.hashes {
            if let FileHash::Sha1(value) = hash {
                ensure!(!sha1, "duplicate source file match SHA-1");
                ensure!(
                    value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit()),
                    "invalid source file match SHA-1"
                );
                ensure!(
                    value.eq_ignore_ascii_case(&summary.sha1),
                    "source file match SHA-1 mismatch"
                );
                sha1 = true;
            }
        }
        ensure!(sha1, "source file match omitted SHA-1");
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchedFileRole {
    Primary,
    Additional,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::ProjectId;

    fn sample_file() -> ProjectFile {
        ProjectFile {
            reference: FileRef {
                project: ProjectRef {
                    source: SourceId("modrinth".into()),
                    id: ProjectId("AANobbMI".into()),
                },
                id: FileId("yaoBL9D9".into()),
            },
            name: "Sodium".into(),
            version: Some("0.6.0".into()),
            release_type: ReleaseType::Release,
            game_versions: vec!["1.21.1".into()],
            loaders: vec!["fabric".into()],
            filename: "sodium-fabric-0.6.0.jar".into(),
            size: 3,
            download_url: Some(Url::parse("https://cdn.modrinth.com/data/sodium.jar").unwrap()),
            hashes: vec![
                FileHash::Md5("d41d8cd98f00b204e9800998ecf8427e".into()),
                FileHash::Sha1("a9993e364706816aba3e25717850c26c9cd0d89d".into()),
            ],
            dependencies: Vec::new(),
        }
    }

    #[test]
    fn project_file_safe_filename_rejects_traversal_and_separators() {
        let mut file = sample_file();
        assert_eq!(file.safe_filename().unwrap(), "sodium-fabric-0.6.0.jar");
        file.filename = "Create 1.21.1.jar".into();
        assert_eq!(file.safe_filename().unwrap(), "Create 1.21.1.jar");

        for bad in [
            "",
            ".",
            "..",
            "../evil.jar",
            "sub/mod.jar",
            r"sub\mod.jar",
            "C:mod.jar",
            "mod\0.jar",
            "mod\n.jar",
        ] {
            file.filename = bad.into();
            assert!(
                matches!(
                    file.safe_filename(),
                    Err(ProjectFileDownloadError::UnsafeFilename { .. })
                ),
                "expected {bad:?} to be rejected"
            );
        }
    }

    #[test]
    fn project_file_download_request_requires_url_and_strong_checksum() {
        let mut file = sample_file();
        let request = file.download_request().unwrap();
        assert_eq!(request.size(), Some(3));
        assert_eq!(request.checksums().len(), 1);
        assert_eq!(request.checksums()[0].algorithm(), ChecksumAlgorithm::Sha1);

        file.hashes = vec![FileHash::Md5("d41d8cd98f00b204e9800998ecf8427e".into())];
        let err = file.download_request().unwrap_err();
        assert!(matches!(
            err.downcast_ref::<ProjectFileDownloadError>(),
            Some(ProjectFileDownloadError::MissingChecksum { .. })
        ));

        file.download_url = None;
        let err = file.download_request().unwrap_err();
        assert!(matches!(
            err.downcast_ref::<ProjectFileDownloadError>(),
            Some(ProjectFileDownloadError::DownloadUnavailable { .. })
        ));
    }
}
