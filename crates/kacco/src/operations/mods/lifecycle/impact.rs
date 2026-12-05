//! Incremental dependency impact analysis for mod lifecycle changes.
//!
//! Inspects relevant mod archives once via [`kacco_lib::local::mcmod::dependency::graph::build`]
//! and computes the delta of problems reported by [`dep_graph::collect_problems`] between the
//! before and after enabled mod sets purely in memory.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use anyhow::{Context, Result};
use kacco_lib::local::{
    mcmod::{
        ModDirectory, ModEntry, VersionConstraint,
        dependency::{
            DependencyKind,
            graph::{
                DependencyGraph, build,
                candidate::ExternalCandidate,
                identifier::DependencyIdentifier,
            },
        },
    },
    modloader::ModLoaderKind,
    runtime::RuntimeEnvironment,
};

use crate::operations::mods::dep_graph::{
    self, CandidateState, ProblemKind, ProblemRecord,
};

/// Describes the enabled-set transition to evaluate against the dependency graph.
pub enum ImpactChange<'a> {
    /// Disabled files becoming enabled, plus any existing enabled files replaced via `force_overwrite`.
    Enable {
        enabling: &'a HashSet<String>,
        overwritten_enabled: &'a HashSet<String>,
    },
    /// Currently enabled files becoming disabled.
    Disable { disabling: &'a HashSet<String> },
    /// Currently enabled files being removed.
    Remove { removing: &'a HashSet<String> },
}

/// Computes newly introduced dependency problems caused by applying `change` to `directory`.
///
/// Pre-existing unrelated problems already present in the directory before the change are excluded.
pub fn analyze(
    directory: &Path,
    loaders: &[ModLoaderKind],
    environment: &RuntimeEnvironment,
    external: &[ExternalCandidate],
    parallelism: usize,
    change: ImpactChange<'_>,
) -> Result<Vec<ProblemRecord>> {
    let mod_dir = ModDirectory::new(directory.to_path_buf())
        .with_context(|| format!("failed to open mod directory {directory:?} for impact check"))?;
    let all_entries = mod_dir.entries()?;
    let currently_enabled: Vec<ModEntry> = all_entries
        .iter()
        .filter(|entry| entry.is_enabled())
        .cloned()
        .collect();

    let (entries_to_inspect, mode) = match &change {
        ImpactChange::Enable { enabling, .. } => {
            if enabling.is_empty() {
                return Ok(Vec::new());
            }
            let mut to_inspect = currently_enabled;
            for entry in &all_entries {
                if !entry.is_enabled() && enabling.contains(entry.filename()) {
                    to_inspect.push(entry.clone());
                }
            }
            (to_inspect, DeltaMode::Enable)
        }
        ImpactChange::Disable { disabling } => {
            if !currently_enabled
                .iter()
                .any(|entry| disabling.contains(entry.filename()))
            {
                return Ok(Vec::new());
            }
            if currently_enabled
                .iter()
                .all(|entry| disabling.contains(entry.filename()))
            {
                return Ok(Vec::new());
            }
            (currently_enabled, DeltaMode::DisableOrRemove)
        }
        ImpactChange::Remove { removing } => {
            if !currently_enabled
                .iter()
                .any(|entry| removing.contains(entry.filename()))
            {
                return Ok(Vec::new());
            }
            if currently_enabled
                .iter()
                .all(|entry| removing.contains(entry.filename()))
            {
                return Ok(Vec::new());
            }
            (currently_enabled, DeltaMode::DisableOrRemove)
        }
    };

    let options = build::BuildOptions::new(environment).with_parallelism(parallelism.max(1));
    let inspected = build::inspect_entries(
        &entries_to_inspect,
        loaders,
        &options,
        |error| {
            tracing::debug!(error = %format!("{error:#}"), "Skipping mod identification error during impact analysis");
        },
        |_, _| Ok(()),
        || Ok(()),
    )?;

    let mut before_graph = build::graph_from_inspected(
        inspected.iter().filter(|item| item.entry.is_enabled()),
    );
    let mut after_graph = match &change {
        ImpactChange::Enable {
            enabling,
            overwritten_enabled,
        } => build::graph_from_inspected(inspected.iter().filter(|item| {
            let filename = item.entry.filename();
            (item.entry.is_enabled() && !overwritten_enabled.contains(filename))
                || enabling.contains(filename)
        })),
        ImpactChange::Disable { disabling } => build::graph_from_inspected(
            inspected
                .iter()
                .filter(|item| item.entry.is_enabled() && !disabling.contains(item.entry.filename())),
        ),
        ImpactChange::Remove { removing } => build::graph_from_inspected(
            inspected
                .iter()
                .filter(|item| item.entry.is_enabled() && !removing.contains(item.entry.filename())),
        ),
    };

    add_external_candidates(&mut before_graph, external);
    add_external_candidates(&mut after_graph, external);

    Ok(compute_problem_delta(&before_graph, &after_graph, mode))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeltaMode {
    Enable,
    DisableOrRemove,
}

/// Computes newly introduced problems between two in-memory dependency graphs.
pub(crate) fn compute_problem_delta(
    before: &DependencyGraph,
    after: &DependencyGraph,
    mode: DeltaMode,
) -> Vec<ProblemRecord> {
    let before_problems = dep_graph::collect_problems(before);
    let after_problems = dep_graph::collect_problems(after);

    let mut before_duplicates: HashMap<(&str, &str), usize> = HashMap::new();
    let mut before_edges: Vec<(EdgeKey<'_>, bool)> = Vec::new();

    for problem in &before_problems {
        match problem.kind {
            ProblemKind::DuplicatePrimary => {
                if let CandidateState::PrimaryDuplicates { count } = problem.candidate_state {
                    before_duplicates.insert((&problem.loader, &problem.modid), count);
                }
            }
            _ => {
                before_edges.push((EdgeKey::from_problem(problem), false));
            }
        }
    }

    let mut delta = Vec::new();
    for problem in after_problems {
        if !matches_mode(problem.kind, mode) {
            continue;
        }
        match problem.kind {
            ProblemKind::DuplicatePrimary => {
                let after_count = match problem.candidate_state {
                    CandidateState::PrimaryDuplicates { count } => count,
                    _ => 0,
                };
                let before_count = before_duplicates
                    .get(&(problem.loader.as_str(), problem.modid.as_str()))
                    .copied()
                    .unwrap_or(0);
                if after_count > before_count {
                    delta.push(problem);
                }
            }
            _ => {
                let key = EdgeKey::from_problem(&problem);
                if let Some((_, used)) = before_edges
                    .iter_mut()
                    .find(|(existing, used)| !*used && *existing == key)
                {
                    *used = true;
                } else {
                    delta.push(problem);
                }
            }
        }
    }
    delta
}

fn matches_mode(kind: ProblemKind, mode: DeltaMode) -> bool {
    match mode {
        DeltaMode::Enable => true,
        DeltaMode::DisableOrRemove => matches!(
            kind,
            ProblemKind::MissingDependency
                | ProblemKind::IncompatibleVersion
                | ProblemKind::UnverifiedDependency
        ),
    }
}

#[derive(PartialEq, Eq)]
struct EdgeKey<'a> {
    kind: ProblemKind,
    loader: &'a str,
    modid: &'a str,
    declared_by: Option<&'a str>,
    relation_kind: Option<DependencyKind>,
    version_requirement: Option<&'a VersionConstraint>,
}

impl<'a> EdgeKey<'a> {
    fn from_problem(problem: &'a ProblemRecord) -> Self {
        Self {
            kind: problem.kind,
            loader: &problem.loader,
            modid: &problem.modid,
            declared_by: problem.declared_by.as_deref(),
            relation_kind: problem.relation_kind,
            version_requirement: problem.version_requirement.as_ref(),
        }
    }
}

fn add_external_candidates(graph: &mut DependencyGraph, external: &[ExternalCandidate]) {
    let mut added: HashSet<(DependencyIdentifier, Option<String>)> = HashSet::new();
    for candidate in external {
        if added.insert((candidate.identifier.clone(), candidate.version.clone())) {
            graph.add_external(ExternalCandidate {
                identifier: candidate.identifier.clone(),
                version: candidate.version.clone(),
            });
        }
    }
}
