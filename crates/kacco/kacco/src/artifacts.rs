//! Host-side lookup and SHA-256 verification for bundled release artifacts staged beside
//! the running executable or beside `kaccod`.
//!
//! Expected digests come directly from `crates/kacco/kacco/artifacts.toml` via `include_str!` so
//! the lock file remains the single source of truth without any build script or Python dependency.

use std::{
    collections::BTreeMap,
    env,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use anyhow::{Context, Result};
use kacco_lib::download::{Checksum, ChecksumAlgorithm};
use serde::Deserialize;
use thiserror::Error;

const ARTIFACTS_TOML: &str = include_str!("../artifacts.toml");
const LOADER_INJECTOR_FILENAME: &str = "mcloader-injector-agent.jar";

/// Locates and verifies the bundled `mcloader-injector-agent.jar`.
///
/// Lookup order:
/// 1. Explicit caller-provided `artifacts_dir` (exact; never silently falls back if missing).
/// 2. Sibling directory of the running executable (plus Cargo debug/test `deps/..` fallback).
/// 3. Sibling directory of `daemon_executable` (or the installed `kaccod` resolved via `daemon.path`).
pub(crate) fn loader_injector_agent(
    artifacts_dir: Option<&Path>,
    daemon_executable: Option<&Path>,
) -> Result<PathBuf> {
    let expected_sha256 = pinned_sha256(LOADER_INJECTOR_FILENAME)?;

    if let Some(dir) = artifacts_dir {
        let candidate = dir.join(LOADER_INJECTOR_FILENAME);
        verify_bundled_file(&candidate, LOADER_INJECTOR_FILENAME, expected_sha256)?;
        return Ok(candidate);
    }

    let mut searched = Vec::new();
    if let Some(exe_dir) = current_exe_dir()? {
        let candidate = resolve_candidate(&exe_dir, LOADER_INJECTOR_FILENAME);
        if fs::symlink_metadata(&candidate).is_ok() {
            verify_bundled_file(&candidate, LOADER_INJECTOR_FILENAME, expected_sha256)?;
            return Ok(candidate);
        }
        searched.push(candidate);
    }

    if let Some(daemon_dir) = resolve_daemon_dir(daemon_executable) {
        let candidate = resolve_candidate(&daemon_dir, LOADER_INJECTOR_FILENAME);
        if !searched.contains(&candidate) {
            if fs::symlink_metadata(&candidate).is_ok() {
                verify_bundled_file(&candidate, LOADER_INJECTOR_FILENAME, expected_sha256)?;
                return Ok(candidate);
            }
            searched.push(candidate);
        }
    }

    let primary = searched
        .into_iter()
        .next()
        .unwrap_or_else(|| PathBuf::from(LOADER_INJECTOR_FILENAME));
    Err(ArtifactError::Missing {
        filename: LOADER_INJECTOR_FILENAME,
        path: primary,
    }
    .into())
}

/// Typed failure when locating or verifying a bundled runtime artifact.
#[derive(Debug, Error)]
pub enum ArtifactError {
    #[error("missing bundled {filename} at {path:?}")]
    Missing {
        filename: &'static str,
        path: PathBuf,
    },
    #[error("bundled {filename} at {path:?} is not a regular file")]
    NotRegularFile {
        filename: &'static str,
        path: PathBuf,
    },
    #[error("bundled {filename} at {path:?} failed SHA-256 verification")]
    ChecksumMismatch {
        filename: &'static str,
        path: PathBuf,
        #[source]
        source: anyhow::Error,
    },
}

fn current_exe_dir() -> Result<Option<PathBuf>> {
    let executable = env::current_exe().context("failed to locate the running executable")?;
    let executable = executable
        .canonicalize()
        .with_context(|| format!("failed to resolve running executable {executable:?}"))?;
    Ok(executable.parent().map(Path::to_path_buf))
}

fn resolve_daemon_dir(configured: Option<&Path>) -> Option<PathBuf> {
    let daemon = match configured {
        Some(path) => path.to_path_buf(),
        None => kacco_exec::daemon::executable().ok()?,
    };
    let canonical = daemon.canonicalize().ok()?;
    canonical.parent().map(Path::to_path_buf)
}

fn resolve_candidate(directory: &Path, filename: &str) -> PathBuf {
    let candidate = directory.join(filename);
    #[cfg(any(test, debug_assertions))]
    if !candidate.exists()
        && directory.file_name().is_some_and(|name| name == "deps")
        && let Some(profile_dir) = directory.parent()
    {
        return profile_dir.join(filename);
    }
    candidate
}

fn verify_bundled_file(path: &Path, filename: &'static str, expected_sha256: &str) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => {}
        Ok(_) => {
            return Err(ArtifactError::NotRegularFile {
                filename,
                path: path.to_path_buf(),
            }
            .into());
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Err(ArtifactError::Missing {
                filename,
                path: path.to_path_buf(),
            }
            .into());
        }
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to inspect bundled {filename} at {path:?}"));
        }
    }

    let checksum = Checksum::new(ChecksumAlgorithm::Sha256, expected_sha256)
        .with_context(|| format!("invalid pinned SHA-256 for {filename}"))?;
    let mut file = File::open(path)
        .with_context(|| format!("failed to open bundled {filename} at {path:?}"))?;
    checksum.verify_reader(&mut file).map_err(|source| {
        anyhow::Error::new(ArtifactError::ChecksumMismatch {
            filename,
            path: path.to_path_buf(),
            source,
        })
    })
}

fn pinned_sha256(filename: &str) -> Result<&'static str> {
    static LOCK: OnceLock<BTreeMap<String, ArtifactEntry>> = OnceLock::new();
    let entries = LOCK.get_or_init(|| {
        let document: ArtifactsFile =
            toml::from_str(ARTIFACTS_TOML).expect("embedded crates/kacco/kacco/artifacts.toml is valid");
        document.artifacts
    });
    let entry = entries
        .get(filename)
        .with_context(|| format!("missing SHA-256 pin for {filename:?} in artifacts.toml"))?;
    Ok(entry.sha256.as_str())
}

#[derive(Deserialize)]
struct ArtifactsFile {
    artifacts: BTreeMap<String, ArtifactEntry>,
}

#[derive(Deserialize)]
struct ArtifactEntry {
    sha256: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_artifacts_lock_contains_valid_loader_injector_pin() {
        let pin = pinned_sha256(LOADER_INJECTOR_FILENAME).unwrap();
        assert_eq!(pin.len(), 64);
        assert!(
            pin.bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
    }
}
