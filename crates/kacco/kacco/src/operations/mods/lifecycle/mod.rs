//! Optimistic single-pass mod lifecycle operations (`enable`, `disable`, `remove`) with
//! outer-only selection safety and in-memory incremental dependency impact analysis.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow, ensure};
use kacco_lib::local::mcmod::{
    ModEntryName,
    file_ops::{self, ValidatedModFile},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::loading::{
    ResolvedScope, scan,
    selection::{
        MatchScope, NestedMatchInfo, NestedOnlyMatchError, QueryKind, ResolveError, Resolver,
        SelectionInput,
    },
};

pub mod impact;
pub mod remove;
pub mod set_enabled;
#[cfg(test)]
mod tests;

pub use remove::Remove;
pub use set_enabled::SetEnabled;

/// Target specification for lifecycle operations: either a user selection or frozen files from an
/// earlier `NeedsConfirmation` response.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum LifecycleTarget {
    Selection(SelectionInput),
    Frozen(Vec<FrozenFile>),
}

/// A concrete outer mod file snapshot frozen before user confirmation to prevent TOCTOU drift.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrozenFile {
    pub filename: String,
    pub size: u64,
}

impl From<&ValidatedModFile> for FrozenFile {
    fn from(file: &ValidatedModFile) -> Self {
        Self {
            filename: file.name.filename().to_owned(),
            size: file.size,
        }
    }
}

/// Structured report when a modid/name/auto query matched only nested sub-mods under
/// [`MatchScope::OuterOnly`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NestedOnlyMatch {
    pub query: String,
    pub matches: Vec<NestedMatchInfo>,
}

pub(super) enum TargetResolution {
    Files(Vec<ValidatedModFile>),
    NestedOnlyMatches(Vec<NestedOnlyMatch>),
}

/// Resolves and validates outer regular mod files for lifecycle mutations.
///
/// Direct file paths and full-directory selections are validated via [`file_ops`] without eagerly
/// parsing JARs; [`QueryKind::ModId`], [`QueryKind::Name`], and fallback [`QueryKind::Auto`]
/// queries resolve through [`Resolver`] under [`MatchScope::OuterOnly`].
pub(super) fn resolve_targets(
    resolved: &ResolvedScope,
    target: LifecycleTarget,
    parallelism: usize,
) -> Result<TargetResolution> {
    match target {
        LifecycleTarget::Frozen(frozen) => {
            ensure!(!frozen.is_empty(), "frozen target list cannot be empty");
            let mut seen = HashSet::new();
            let mut files = Vec::with_capacity(frozen.len());
            for entry in frozen {
                let validated =
                    file_ops::validate_direct_regular_mod_filename(&resolved.directory, &entry.filename)?;
                if validated.size != entry.size {
                    return Err(LifecycleTargetError::FrozenFileChanged {
                        path: validated.path,
                        expected_size: entry.size,
                        actual_size: validated.size,
                    }
                    .into());
                }
                if seen.insert(validated.name.filename().to_owned()) {
                    files.push(validated);
                }
            }
            Ok(TargetResolution::Files(files))
        }
        LifecycleTarget::Selection(selection_input) => {
            let selection = selection_input.into_selection()?;
            ensure!(!selection.is_empty(), "target selection cannot be empty");
            if selection.all {
                return Ok(TargetResolution::Files(collect_all_regular_mod_files(
                    &resolved.directory,
                )?));
            }

            let mut resolver: Option<Resolver<'_>> = None;
            let mut files = Vec::new();
            let mut seen = HashSet::new();
            let mut nested_only = Vec::new();

            for query in selection.queries {
                if matches!(query.kind, QueryKind::File) {
                    let candidate = resolved.scope.file_path(Path::new(&query.value))?;
                    let validated =
                        file_ops::validate_direct_regular_mod_file(&resolved.directory, &candidate)?;
                    if seen.insert(validated.name.filename().to_owned()) {
                        files.push(validated);
                    }
                    continue;
                }

                if matches!(query.kind, QueryKind::Auto)
                    && let Some(validated) =
                        try_resolve_direct_auto(&resolved.directory, &resolved.scope, &query.value)?
                {
                    if seen.insert(validated.name.filename().to_owned()) {
                        files.push(validated);
                    }
                    continue;
                }

                let active_resolver = match resolver.as_mut() {
                    Some(existing) => existing,
                    None => {
                        let scan_session =
                            scan::ScanSession::new(resolved.loaders.clone(), &resolved.environment)
                                .with_options(scan::Options::from(parallelism))?;
                        let scope = resolved.scope.clone();
                        resolver.insert(
                            Resolver::new(scan_session, scope)
                                .with_match_scope(MatchScope::OuterOnly),
                        )
                    }
                };

                match active_resolver.resolve(query) {
                    Ok(selected) => {
                        for item in selected {
                            let validated = file_ops::validate_direct_regular_mod_file(
                                &resolved.directory,
                                item.scanned.file.entry.path(),
                            )?;
                            if seen.insert(validated.name.filename().to_owned()) {
                                files.push(validated);
                            }
                        }
                    }
                    Err(ResolveError::Input(error)) => {
                        if let Some(nested) = error.downcast_ref::<NestedOnlyMatchError>() {
                            nested_only.push(NestedOnlyMatch {
                                query: nested.query.clone(),
                                matches: nested.matches.clone(),
                            });
                        } else {
                            return Err(error);
                        }
                    }
                    Err(ResolveError::Execution(error)) => return Err(error),
                }
            }

            if !nested_only.is_empty() {
                return Ok(TargetResolution::NestedOnlyMatches(nested_only));
            }
            Ok(TargetResolution::Files(files))
        }
    }
}

fn try_resolve_direct_auto(
    directory: &Path,
    scope: &super::loading::selection::Scope,
    value: &std::ffi::OsStr,
) -> Result<Option<ValidatedModFile>> {
    let candidate = match scope.file_path(Path::new(value)) {
        Ok(path) => path,
        Err(_) => return Ok(None),
    };
    let looks_like_mod_filename = candidate
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| ModEntryName::new(name).is_ok());
    if !looks_like_mod_filename {
        return Ok(None);
    }
    match fs::symlink_metadata(&candidate) {
        Ok(_) => Ok(Some(file_ops::validate_direct_regular_mod_file(
            directory, &candidate,
        )?)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => {
            Err(anyhow!(error).context(format!("failed to inspect mod path {candidate:?}")))
        }
    }
}

fn collect_all_regular_mod_files(directory: &Path) -> Result<Vec<ValidatedModFile>> {
    file_ops::canonical_mod_directory(directory)?;
    let entries = fs::read_dir(directory)
        .with_context(|| format!("failed to read mod directory {directory:?}"))?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry
            .with_context(|| format!("failed to read entry in mod directory {directory:?}"))?;
        let filename = entry.file_name();
        let bytes = filename.as_encoded_bytes();
        if !bytes.ends_with(b".jar") && !bytes.ends_with(b".jar.disabled") {
            continue;
        }
        files.push(file_ops::validate_direct_regular_mod_file(
            directory,
            &entry.path(),
        )?);
    }
    files.sort_by(|left, right| left.name.filename().cmp(right.name.filename()));
    Ok(files)
}

#[derive(Debug, Error)]
enum LifecycleTargetError {
    #[error(
        "target file {path:?} changed before confirmation completed (expected {expected_size} bytes, found {actual_size} bytes)"
    )]
    FrozenFileChanged {
        path: PathBuf,
        expected_size: u64,
        actual_size: u64,
    },
}
