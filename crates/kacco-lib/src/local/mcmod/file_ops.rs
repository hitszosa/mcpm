//! Safe single-directory mod file validation, renaming, and removal primitives.
//!
//! All checks inspect file entries via [`std::fs::symlink_metadata`] and canonical directory
//! boundaries so symbolic links, directories, special files, and path traversals are always
//! rejected.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use anyhow::{Context, Result};
use thiserror::Error;

use super::ModEntryName;

/// A validated regular mod file located directly inside a target mod directory.
#[derive(Debug, Clone)]
pub struct ValidatedModFile {
    pub path: PathBuf,
    pub name: ModEntryName,
    pub size: u64,
}

/// Result of inspecting the destination path before renaming a mod file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenameTargetState {
    Available,
    WillOverwriteRegularFile,
}

/// Validates that `directory` exists and returns its canonical path.
pub fn canonical_mod_directory(directory: &Path) -> Result<PathBuf> {
    let canonical = fs::canonicalize(directory)
        .with_context(|| format!("failed to resolve mod directory {directory:?}"))?;
    let metadata = fs::metadata(&canonical)
        .with_context(|| format!("failed to inspect mod directory {directory:?}"))?;
    if !metadata.is_dir() {
        return Err(ModFileOpError::NotDirectory {
            path: directory.to_path_buf(),
        }
        .into());
    }
    Ok(canonical)
}

/// Validates that `path` refers to an existing regular `.jar` or `.jar.disabled` file directly
/// inside `directory` (never a symbolic link, directory, or path outside `directory`).
pub fn validate_direct_regular_mod_file(directory: &Path, path: &Path) -> Result<ValidatedModFile> {
    let canonical_dir = canonical_mod_directory(directory)?;
    validate_direct_regular_mod_file_in(directory, &canonical_dir, path)
}

/// Validates that `filename` names an existing regular `.jar` or `.jar.disabled` file directly
/// inside `directory`.
pub fn validate_direct_regular_mod_filename(
    directory: &Path,
    filename: &str,
) -> Result<ValidatedModFile> {
    validate_single_filename_segment(filename)?;
    let canonical_dir = canonical_mod_directory(directory)?;
    let path = directory.join(filename);
    validate_direct_regular_mod_file_in(directory, &canonical_dir, &path)
}

fn validate_direct_regular_mod_file_in(
    directory: &Path,
    canonical_dir: &Path,
    path: &Path,
) -> Result<ValidatedModFile> {
    let filename = path
        .file_name()
        .ok_or_else(|| ModFileOpError::OutsideDirectory {
            path: path.to_path_buf(),
            directory: directory.to_path_buf(),
        })?
        .to_str()
        .ok_or_else(|| ModFileOpError::InvalidFilename {
            path: path.to_path_buf(),
        })?;
    validate_single_filename_segment(filename)?;
    let name = ModEntryName::new(filename)
        .with_context(|| format!("invalid mod filename in path {path:?}"))?;

    let parent = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let canonical_parent = fs::canonicalize(parent).map_err(|_| ModFileOpError::OutsideDirectory {
        path: path.to_path_buf(),
        directory: directory.to_path_buf(),
    })?;
    if canonical_parent != canonical_dir {
        return Err(ModFileOpError::OutsideDirectory {
            path: path.to_path_buf(),
            directory: directory.to_path_buf(),
        }
        .into());
    }

    let direct_path = directory.join(name.filename());
    let metadata = fs::symlink_metadata(&direct_path)
        .with_context(|| format!("failed to inspect mod file {direct_path:?}"))?;
    reject_non_regular_source(&direct_path, &metadata)?;

    Ok(ValidatedModFile {
        path: direct_path,
        name,
        size: metadata.len(),
    })
}

/// Checks whether `target_name` inside `directory` can safely receive a rename.
///
/// Symbolic links, directories, and non-regular files at the target path are always rejected even
/// when `force_overwrite` is `true`.
pub fn validate_rename_target(
    directory: &Path,
    target_name: &ModEntryName,
    force_overwrite: bool,
) -> Result<RenameTargetState> {
    validate_single_filename_segment(target_name.filename())?;
    let target_path = directory.join(target_name.filename());
    match fs::symlink_metadata(&target_path) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err(ModFileOpError::TargetIsSymlink { path: target_path }.into());
            }
            if metadata.is_dir() {
                return Err(ModFileOpError::TargetIsDirectory { path: target_path }.into());
            }
            if !metadata.is_file() {
                return Err(ModFileOpError::TargetNotRegularFile { path: target_path }.into());
            }
            if !force_overwrite {
                return Err(ModFileOpError::TargetAlreadyExists { path: target_path }.into());
            }
            Ok(RenameTargetState::WillOverwriteRegularFile)
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(RenameTargetState::Available)
        }
        Err(error) => {
            Err(error).with_context(|| format!("failed to inspect target path {target_path:?}"))
        }
    }
}

/// Safely renames a direct regular mod file inside `directory` to `target_name`.
pub fn rename_mod_file(
    directory: &Path,
    source_name: &ModEntryName,
    target_name: &ModEntryName,
    force_overwrite: bool,
) -> Result<PathBuf> {
    let source = validate_direct_regular_mod_filename(directory, source_name.filename())?;
    if source.name == *target_name {
        return Ok(source.path);
    }
    validate_rename_target(directory, target_name, force_overwrite)?;
    let target_path = directory.join(target_name.filename());
    fs::rename(&source.path, &target_path).with_context(|| {
        format!(
            "failed to rename mod file {:?} to {:?}",
            source.path, target_path
        )
    })?;
    Ok(target_path)
}

/// Safely removes a direct regular mod file inside `directory`.
pub fn remove_mod_file(directory: &Path, name: &ModEntryName) -> Result<u64> {
    let validated = validate_direct_regular_mod_filename(directory, name.filename())?;
    fs::remove_file(&validated.path)
        .with_context(|| format!("failed to remove mod file {:?}", validated.path))?;
    Ok(validated.size)
}

fn validate_single_filename_segment(filename: &str) -> Result<()> {
    let mut components = Path::new(filename).components();
    match (components.next(), components.next()) {
        (Some(Component::Normal(_)), None)
            if !filename.contains('/') && !filename.contains('\\') =>
        {
            Ok(())
        }
        _ => Err(ModFileOpError::InvalidFilenameSegment {
            filename: filename.to_owned(),
        }
        .into()),
    }
}

fn reject_non_regular_source(path: &Path, metadata: &fs::Metadata) -> Result<()> {
    if metadata.file_type().is_symlink() {
        return Err(ModFileOpError::SymlinkNotAllowed {
            path: path.to_path_buf(),
        }
        .into());
    }
    if metadata.is_dir() {
        return Err(ModFileOpError::DirectoryNotAllowed {
            path: path.to_path_buf(),
        }
        .into());
    }
    if !metadata.is_file() {
        return Err(ModFileOpError::NotRegularFile {
            path: path.to_path_buf(),
        }
        .into());
    }
    Ok(())
}

/// Errors returned by safe mod file operations.
#[derive(Debug, Error)]
pub enum ModFileOpError {
    #[error("mod directory path {path:?} is not a directory")]
    NotDirectory { path: PathBuf },
    #[error("mod file {path:?} is outside target directory {directory:?}")]
    OutsideDirectory { path: PathBuf, directory: PathBuf },
    #[error("mod path {path:?} has an invalid filename")]
    InvalidFilename { path: PathBuf },
    #[error("invalid mod filename {filename:?}: must be a single filename without path separators")]
    InvalidFilenameSegment { filename: String },
    #[error("refusing to operate on symbolic link {path:?}")]
    SymlinkNotAllowed { path: PathBuf },
    #[error("refusing to operate on directory {path:?}")]
    DirectoryNotAllowed { path: PathBuf },
    #[error("refusing to operate on non-regular file {path:?}")]
    NotRegularFile { path: PathBuf },
    #[error("target file {path:?} already exists")]
    TargetAlreadyExists { path: PathBuf },
    #[error("refusing to overwrite symbolic link {path:?}")]
    TargetIsSymlink { path: PathBuf },
    #[error("refusing to overwrite directory {path:?}")]
    TargetIsDirectory { path: PathBuf },
    #[error("refusing to overwrite non-regular file {path:?}")]
    TargetNotRegularFile { path: PathBuf },
}
