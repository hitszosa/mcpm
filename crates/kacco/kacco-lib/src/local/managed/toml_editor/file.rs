//! Shared regular-file TOML reading, validation-safe inspection, and CST parsing helpers reused
//! across `conf.toml`, `launch.toml`, `node.toml`, and `velocity.toml` editors.

// Imports

use std::{fs, io, path::Path};

use anyhow::{Context, Result, bail};
use toml_edit::DocumentMut;

use crate::local::managed::config_doc::FileValidation;

enum TomlReadOutcome {
    Missing,
    NonRegular,
    InspectError(anyhow::Error),
    ReadError(anyhow::Error),
    Regular(String),
}

fn inspect_toml_file(path: &Path, label: &str) -> TomlReadOutcome {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.is_file() {
                return TomlReadOutcome::NonRegular;
            }
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return TomlReadOutcome::Missing;
        }
        Err(error) => {
            return TomlReadOutcome::InspectError(
                anyhow::Error::new(error).context(format!("failed to inspect {label} at {path:?}")),
            );
        }
    }
    match fs::read_to_string(path).with_context(|| format!("failed to read {label} at {path:?}")) {
        Ok(text) => TomlReadOutcome::Regular(text),
        Err(error) => TomlReadOutcome::ReadError(error),
    }
}

/// Reads an existing regular TOML file at `path`, rejecting symlinks, non-regular files, and
/// missing files.
pub fn read_existing_toml(path: &Path, label: &str) -> Result<String> {
    match read_optional_toml(path, label)? {
        Some(text) => Ok(text),
        None => bail!("{label} does not exist at {}", path.display()),
    }
}

/// Reads a regular TOML file at `path`, returning `Ok(None)` when absent and rejecting symlinks
/// or non-regular files.
pub fn read_optional_toml(path: &Path, label: &str) -> Result<Option<String>> {
    match inspect_toml_file(path, label) {
        TomlReadOutcome::Missing => Ok(None),
        TomlReadOutcome::NonRegular => {
            bail!("refusing to read non-regular {label} at {}", path.display())
        }
        TomlReadOutcome::InspectError(error) | TomlReadOutcome::ReadError(error) => Err(error),
        TomlReadOutcome::Regular(text) => Ok(Some(text)),
    }
}

/// Validates presence, regular-file status, UTF-8 readability, and domain content of one TOML
/// file, reporting every per-file failure inside [`FileValidation`] instead of aborting callers
/// such as `config validate --all`.
pub fn validate_optional_toml(
    path: &Path,
    label: &str,
    missing_is_ok: bool,
    validate_text: impl FnOnce(&str) -> Vec<String>,
) -> FileValidation {
    match inspect_toml_file(path, label) {
        TomlReadOutcome::Missing => FileValidation {
            exists: Some(false),
            valid: missing_is_ok,
            errors: if missing_is_ok {
                Vec::new()
            } else {
                vec![format!("{label} does not exist at {}", path.display())]
            },
        },
        TomlReadOutcome::NonRegular => FileValidation {
            exists: Some(true),
            valid: false,
            errors: vec![format!("{label} is not a regular file at {}", path.display())],
        },
        TomlReadOutcome::InspectError(error) => FileValidation {
            exists: None,
            valid: false,
            errors: vec![format!("{error:#}")],
        },
        TomlReadOutcome::ReadError(error) => FileValidation {
            exists: Some(true),
            valid: false,
            errors: vec![format!("{error:#}")],
        },
        TomlReadOutcome::Regular(text) => {
            let errors = validate_text(&text);
            FileValidation {
                exists: Some(true),
                valid: errors.is_empty(),
                errors,
            }
        }
    }
}

/// Parses `text` into a lossless `toml_edit::DocumentMut` with file-path context.
pub fn parse_cst(text: &str, path: &Path) -> Result<DocumentMut> {
    text.parse::<DocumentMut>()
        .with_context(|| format!("failed to parse TOML at {path:?}"))
}
