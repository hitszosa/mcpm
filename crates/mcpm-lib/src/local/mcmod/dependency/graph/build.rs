//! Builds dependency graphs from directories, retaining skipped identification failures.

use std::collections::HashMap;

use anyhow::{Context, Result};
use mcpm_exec::error::ErrorReport;

use crate::local::{
    mcmod::{self, IdentificationErrorAction, ModDirectory, ModEntry, ModMeta},
    modloader::{LoaderId, ModLoaderMeta},
    runtime::RuntimeEnvironment,
};

use super::DependencyGraph;

pub use super::diagnostic::IdentificationFailure;

/// Configuration for directory dependency graph construction.
#[derive(Debug, Clone, Copy)]
pub struct BuildOptions<'a> {
    /// Whether disabled mod files (`.jar.disabled`) participate in graph construction.
    pub include_disabled: bool,
    /// Shared runtime resources used for read-only mod cache lookups.
    pub environment: &'a RuntimeEnvironment,
    /// Maximum number of outer mod files inspected concurrently (`0` is treated as `1`).
    pub parallelism: usize,
}

impl<'a> BuildOptions<'a> {
    /// Inspects enabled files serially with the supplied runtime resources.
    pub fn new(environment: &'a RuntimeEnvironment) -> Self {
        Self {
            include_disabled: false,
            environment,
            parallelism: 1,
        }
    }

    pub fn with_include_disabled(mut self, include_disabled: bool) -> Self {
        self.include_disabled = include_disabled;
        self
    }

    pub fn with_parallelism(mut self, parallelism: usize) -> Self {
        self.parallelism = parallelism;
        self
    }
}

/// Builds a declaration graph from outer files and their declared nested archives.
/// Skipped loader errors are reported to the caller and retained in the graph.
pub fn build(
    directory: &ModDirectory,
    loaders: &HashMap<LoaderId, ModLoaderMeta>,
    options: &BuildOptions<'_>,
    on_error: impl FnMut(&anyhow::Error),
) -> Result<DependencyGraph> {
    build_with_progress(
        directory,
        loaders,
        options,
        on_error,
        |_, _| Ok(()),
        || Ok(()),
    )
}

/// Reports initial progress and each completed outer file on the calling thread.
/// Checkpoint and progress errors stop the build after in-flight inspections finish.
pub fn build_with_progress(
    directory: &ModDirectory,
    loaders: &HashMap<LoaderId, ModLoaderMeta>,
    options: &BuildOptions<'_>,
    mut on_error: impl FnMut(&anyhow::Error),
    mut on_progress: impl FnMut(usize, usize) -> Result<()>,
    checkpoint: impl Fn() -> Result<()>,
) -> Result<DependencyGraph> {
    checkpoint()?;
    options.environment.mods_cache()?;
    let mut entries = directory.entries()?;
    entries.retain(|entry| options.include_disabled || entry.is_enabled());
    let total = entries.len();
    tracing::debug!(
        total,
        include_disabled = options.include_disabled,
        parallelism = options.parallelism.max(1),
        "Building dependency graph"
    );
    on_progress(0, total)?;

    let mut results = Vec::with_capacity(total);
    results.resize_with(total, || None);
    let mut completed = 0;
    crate::blocking::run(
        total,
        options.parallelism,
        |index| inspect_entry(&entries[index], loaders, options),
        checkpoint,
        |index, inspected| {
            let inspected = inspected?;
            for failure in &inspected.failures {
                let error = failure.error.clone().into_error();
                on_error(&error);
            }
            results[index] = Some(inspected);
            completed += 1;
            on_progress(completed, total)
        },
    )?;

    let mut graph = DependencyGraph::new();
    for result in results {
        let inspected = result.expect("successful run delivers every inspection");
        for metadata in &inspected.metadata {
            graph.add_modfile(metadata);
        }
        graph.identification_failures.extend(inspected.failures);
    }
    graph.identification_failures.sort_by(|left, right| {
        left.path
            .cmp(&right.path)
            .then_with(|| left.loader.cmp(&right.loader))
    });
    Ok(graph)
}

// region: inspect_entry

fn inspect_entry(
    entry: &ModEntry,
    loaders: &HashMap<LoaderId, ModLoaderMeta>,
    options: &BuildOptions<'_>,
) -> Result<InspectedEntry> {
    let mut failures = Vec::new();
    let mut file = mcmod::open(
        entry.clone(),
        loaders.clone(),
        options.environment,
        |entry, loader, _, error| {
            failures.push(IdentificationFailure {
                path: entry.path().to_owned(),
                loader: loader.id().as_str().to_owned(),
                error: ErrorReport::capture(error),
            });
            IdentificationErrorAction::Skip
        },
    )
    .with_context(|| format!("failed to build dependency graph from {:?}", entry.path()))?
    .file;
    file.metadata
        .sort_by(|left, right| left.loader.id().cmp(right.loader.id()));
    failures.sort_by(|left, right| left.loader.cmp(&right.loader));
    Ok(InspectedEntry {
        metadata: file.metadata,
        failures,
    })
}

struct InspectedEntry {
    metadata: Vec<ModMeta>,
    failures: Vec<IdentificationFailure>,
}

// endregion
