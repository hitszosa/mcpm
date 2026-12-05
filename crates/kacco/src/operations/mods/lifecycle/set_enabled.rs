//! Optimistic single-pass mod enable/disable operation (`mod.set_enabled`).

use std::{collections::HashSet, path::PathBuf};

use anyhow::{Context, Result, ensure};
use kacco_exec::operation::Operation;
use kacco_lib::local::mcmod::{
    ModEntryName,
    file_ops::{self, RenameTargetState, ValidatedModFile},
};
use serde::{Deserialize, Serialize};

use super::{
    FrozenFile, LifecycleTarget, NestedOnlyMatch, TargetResolution,
    impact::{self, ImpactChange},
    resolve_targets,
};
use crate::operations::mods::{dep_graph::ProblemRecord, loading::ScopeInput};

// region: set_enabled

/// Enables (`.jar.disabled` -> `.jar`) or disables (`.jar` -> `.jar.disabled`) selected outer mod
/// archives with incremental dependency impact checking.
pub struct SetEnabled;

impl Operation for SetEnabled {
    const ID: &'static str = "mod.set_enabled";
    type Input = Input;
    type Output = Output;

    async fn run(input: Input) -> Result<Self::Output> {
        let backend_config = crate::config::current();
        tokio::task::spawn_blocking(move || execute(input, &backend_config))
            .await
            .context("mod enable/disable worker failed")?
    }
}

/// Request payload for `mod.set_enabled`.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub scope: ScopeInput,
    pub target: LifecycleTarget,
    pub enabled: bool,
    /// Allows replacing an existing regular file at the destination path.
    #[serde(default)]
    pub force_overwrite: bool,
    /// Allows applying the transition even when new dependency impacts are detected.
    #[serde(default)]
    pub allow_impacts: bool,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub parallelism: Option<usize>,
}

/// Per-file outcome status for `mod.set_enabled`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemStatus {
    Enabled,
    Disabled,
    AlreadyEnabled,
    AlreadyDisabled,
}

impl ItemStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Disabled => "disabled",
            Self::AlreadyEnabled => "already_enabled",
            Self::AlreadyDisabled => "already_disabled",
        }
    }
}

/// Planned or applied state change for one outer mod file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRecord {
    pub source_path: PathBuf,
    pub target_path: PathBuf,
    pub source_filename: String,
    pub target_filename: String,
    pub status: ItemStatus,
    pub overwrote_existing: bool,
}

/// Result of `mod.set_enabled`.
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
        frozen: Vec<FrozenFile>,
        items: Vec<ItemRecord>,
        impacts: Vec<ProblemRecord>,
    },
    NestedOnlyMatches {
        matches: Vec<NestedOnlyMatch>,
    },
}

// endregion

struct PlannedTransition {
    source: ValidatedModFile,
    target_name: ModEntryName,
    record: ItemRecord,
    will_rename: bool,
}

fn execute(input: Input, backend_config: &crate::config::BackendConfig) -> Result<Output> {
    let resolved = input.scope.resolve_with_config(backend_config)?;
    let parallelism = input
        .parallelism
        .unwrap_or_else(|| backend_config.runtime.default_parallelism().get())
        .max(1);

    let files = match resolve_targets(&resolved, input.target, parallelism)? {
        TargetResolution::Files(files) => files,
        TargetResolution::NestedOnlyMatches(matches) => {
            return Ok(Output::NestedOnlyMatches { matches });
        }
    };

    let mut plans = Vec::with_capacity(files.len());
    let mut claimed_targets = HashSet::new();
    let mut changing_sources = HashSet::new();
    let mut overwritten_enabled = HashSet::new();

    for file in files {
        let target_name = file.name.toggled_filename(input.enabled);
        let source_filename = file.name.filename().to_owned();
        let target_filename = target_name.filename().to_owned();

        if file.name == target_name {
            let status = if input.enabled {
                ItemStatus::AlreadyEnabled
            } else {
                ItemStatus::AlreadyDisabled
            };
            plans.push(PlannedTransition {
                record: ItemRecord {
                    source_path: file.path.clone(),
                    target_path: file.path.clone(),
                    source_filename,
                    target_filename,
                    status,
                    overwrote_existing: false,
                },
                source: file,
                target_name,
                will_rename: false,
            });
            continue;
        }

        ensure!(
            claimed_targets.insert(target_filename.clone()),
            "multiple selected files map to the same target filename {target_filename:?}"
        );
        let target_state =
            file_ops::validate_rename_target(&resolved.directory, &target_name, input.force_overwrite)?;
        let overwrote_existing = matches!(target_state, RenameTargetState::WillOverwriteRegularFile);
        if input.enabled && overwrote_existing {
            overwritten_enabled.insert(target_filename.clone());
        }
        changing_sources.insert(source_filename.clone());

        let target_path = resolved.directory.join(&target_filename);
        let status = if input.enabled {
            ItemStatus::Enabled
        } else {
            ItemStatus::Disabled
        };
        plans.push(PlannedTransition {
            record: ItemRecord {
                source_path: file.path.clone(),
                target_path,
                source_filename,
                target_filename,
                status,
                overwrote_existing,
            },
            source: file,
            target_name,
            will_rename: true,
        });
    }

    let impacts = if changing_sources.is_empty() {
        Vec::new()
    } else {
        let change = if input.enabled {
            ImpactChange::Enable {
                enabling: &changing_sources,
                overwritten_enabled: &overwritten_enabled,
            }
        } else {
            ImpactChange::Disable {
                disabling: &changing_sources,
            }
        };
        impact::analyze(
            &resolved.directory,
            &resolved.loaders,
            &resolved.environment,
            &resolved.external,
            parallelism,
            change,
        )?
    };

    if input.dry_run {
        return Ok(Output::DryRun {
            directory: resolved.directory,
            items: plans.into_iter().map(|plan| plan.record).collect(),
            impacts,
        });
    }

    if !impacts.is_empty() && !input.allow_impacts {
        let frozen = plans.iter().map(|plan| FrozenFile::from(&plan.source)).collect();
        return Ok(Output::NeedsConfirmation {
            directory: resolved.directory,
            frozen,
            items: plans.into_iter().map(|plan| plan.record).collect(),
            impacts,
        });
    }

    let mut applied = Vec::with_capacity(plans.len());
    for plan in plans {
        if plan.will_rename {
            file_ops::rename_mod_file(
                &resolved.directory,
                &plan.source.name,
                &plan.target_name,
                input.force_overwrite,
            )?;
        }
        applied.push(plan.record);
    }

    Ok(Output::Applied {
        directory: resolved.directory,
        items: applied,
        ignored_impacts: impacts,
    })
}
