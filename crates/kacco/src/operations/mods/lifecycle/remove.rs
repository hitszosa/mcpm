//! Optimistic single-pass mod removal operation (`mod.remove`).

use std::{collections::HashSet, path::PathBuf};

use anyhow::{Context, Result};
use kacco_exec::operation::Operation;
use kacco_lib::local::mcmod::file_ops;
use serde::{Deserialize, Serialize};

use super::{
    FrozenFile, LifecycleTarget, NestedOnlyMatch, TargetResolution,
    impact::{self, ImpactChange},
    resolve_targets,
};
use crate::operations::mods::{dep_graph::ProblemRecord, loading::ScopeInput};

// region: remove

/// Safely removes selected outer `.jar` / `.jar.disabled` mod files without touching `ModsCacheDir`,
/// checking incremental dependency impacts and full-directory removal confirmation gates.
pub struct Remove;

impl Operation for Remove {
    const ID: &'static str = "mod.remove";
    type Input = Input;
    type Output = Output;

    async fn run(input: Input) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        tokio::task::spawn_blocking(move || execute(input, &backend_config))
            .await
            .context("mod removal worker failed")?
    }
}

/// Request payload for `mod.remove`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub scope: ScopeInput,
    pub target: LifecycleTarget,
    /// Explicit confirmation allowing full-directory removal when `Selection::all` is set.
    #[serde(default)]
    pub confirm_all: bool,
    /// Allows removing files even when new dependency impacts are detected.
    #[serde(default)]
    pub allow_impacts: bool,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub parallelism: Option<usize>,
}

/// Per-file outcome status for `mod.remove`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Removed,
    WouldRemove,
}

impl ItemStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Removed => "removed",
            Self::WouldRemove => "would_remove",
        }
    }
}

/// Planned or removed outer mod file summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRecord {
    pub path: PathBuf,
    pub filename: String,
    pub size: u64,
    pub enabled: bool,
    pub status: ItemStatus,
}

/// Result of `mod.remove`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Output {
    Applied {
        directory: PathBuf,
        items: Vec<ItemRecord>,
        ignored_impacts: Vec<ProblemRecord>,
    },
    DryRun {
        directory: PathBuf,
        items: Vec<ItemRecord>,
        impacts: Vec<ProblemRecord>,
    },
    NeedsConfirmation {
        directory: PathBuf,
        remove_all: bool,
        frozen: Vec<FrozenFile>,
        items: Vec<ItemRecord>,
        impacts: Vec<ProblemRecord>,
    },
    NestedOnlyMatches {
        matches: Vec<NestedOnlyMatch>,
    },
}

// endregion

fn execute(input: Input, backend_config: &crate::config::BackendConfig) -> Result<Output> {
    let resolved = input.scope.resolve_with_config(backend_config)?;
    let parallelism = input
        .parallelism
        .unwrap_or_else(|| backend_config.runtime.default_parallelism().get())
        .max(1);
    let is_all = matches!(
        &input.target,
        LifecycleTarget::Selection(selection) if selection.is_all()
    );

    let files = match resolve_targets(&resolved, input.target, parallelism)? {
        TargetResolution::Files(files) => files,
        TargetResolution::NestedOnlyMatches(matches) => {
            return Ok(Output::NestedOnlyMatches { matches });
        }
    };

    if files.is_empty() {
        return Ok(if input.dry_run {
            Output::DryRun {
                directory: resolved.directory,
                items: Vec::new(),
                impacts: Vec::new(),
            }
        } else {
            Output::Applied {
                directory: resolved.directory,
                items: Vec::new(),
                ignored_impacts: Vec::new(),
            }
        });
    }

    let enabled_removing: HashSet<String> = files
        .iter()
        .filter(|file| file.name.is_enabled())
        .map(|file| file.name.filename().to_owned())
        .collect();

    let impacts = if enabled_removing.is_empty() {
        Vec::new()
    } else {
        impact::analyze(
            &resolved.directory,
            &resolved.loaders,
            &resolved.environment,
            &resolved.external,
            parallelism,
            ImpactChange::Remove {
                removing: &enabled_removing,
            },
        )?
    };

    let planned_items = |status: ItemStatus| -> Vec<ItemRecord> {
        files
            .iter()
            .map(|file| ItemRecord {
                path: file.path.clone(),
                filename: file.name.filename().to_owned(),
                size: file.size,
                enabled: file.name.is_enabled(),
                status,
            })
            .collect()
    };

    if input.dry_run {
        return Ok(Output::DryRun {
            directory: resolved.directory,
            items: planned_items(ItemStatus::WouldRemove),
            impacts,
        });
    }

    let needs_all_confirm = is_all && !input.confirm_all;
    let needs_impact_confirm = !impacts.is_empty() && !input.allow_impacts;
    if needs_all_confirm || needs_impact_confirm {
        let frozen = files.iter().map(FrozenFile::from).collect();
        return Ok(Output::NeedsConfirmation {
            directory: resolved.directory,
            remove_all: needs_all_confirm,
            frozen,
            items: planned_items(ItemStatus::WouldRemove),
            impacts,
        });
    }

    let mut removed = Vec::with_capacity(files.len());
    for file in files {
        let size = file_ops::remove_mod_file(&resolved.directory, &file.name)?;
        removed.push(ItemRecord {
            path: file.path,
            filename: file.name.filename().to_owned(),
            size,
            enabled: file.name.is_enabled(),
            status: ItemStatus::Removed,
        });
    }

    Ok(Output::Applied {
        directory: resolved.directory,
        items: removed,
        ignored_impacts: impacts,
    })
}
