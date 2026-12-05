//! Source-identification CLI options and ordered presentation of the Host result stream.

use crate::commands::supports::mods::reuse::QueryArgs;
use mcpm_lib::local::cache::mods::ModsCacheSelection;
use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Result, ensure};
use clap::Args;
use mcpm_backend::operations::mods::source::identify::{Event, Identify, Input, Target};
use mcpm_rich::rich;
use std::num::NonZeroUsize;
use std::sync::Arc;

use super::SourcesArgs;
use crate::{
    cli::mirror::MirrorArgs,
    commands::execution::Runtime,
    help::{self, Help},
};

mod columns;
mod model;
mod output;
pub(in crate::commands) use model::Location;

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Input & Sources",
        &rich!(
            "
            - Paths are literal file paths on the selected host (supports `--ssh`); file reads, cache lookups, and source requests run there. Redirected stdin appends one path per line.
            - Without `--source`/`--sources`, configured default sources are queried concurrently and printed in source order.
            - Unmatched files are reported as `unmatched`; preparation or source failures exit non-zero while preserving available matches.
            "
        ),
    );
    help.section(
        "Cache Reuse",
        &rich!(
            "
            - The default cache is read-only: hits skip source requests, and misses never write.
            - `-f`/`--force` bypasses cached hits and queries selected sources directly; `--no-cache` disables cache lookup; `--cache-dir` selects an initialized cache on the file host.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} mods source identify ./mods/create.jar`
            - `{tools} mods source identify --sources modrinth,curseforge a.jar b.jar`
            - `{tools} mods source identify --source 'curseforge@KEY' -f create.jar`
            - `printf '%s\\n' ./mods/a.jar ./mods/b.jar | {tools} mods source identify`

            `{tools} --raw mods source identify -H ./mods/create.jar --columns path,source,project,id,status,query_status,cache_coverage,origin`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): grouped fields; `-C`/`--columns`/`--column` filter fields.
            - [Raw](primary) (TSV; `--raw` or redirected stdout): `-H`/`--headers` adds a header row; optional columns `query_status`, `cache_coverage`, and `origin` report lookup details.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(in crate::commands) struct IdentifyArgs {
    #[arg(
        value_name = "PATH",
        num_args = 0..,
        help = help::inline(&rich!(
            "Files to identify (remote paths with `--ssh`) by their contents, not their names"
        ))
    )]
    paths: Vec<PathBuf>,
    #[command(flatten)]
    options: IdentifyOptions,
    /// Initialized cache directory on the file host.
    #[arg(
        long,
        value_name = "PATH",
        conflicts_with = "no_cache",
        help_heading = "Query options"
    )]
    cache_dir: Option<PathBuf>,
}

/// Source and presentation options, independent of local path selection.
#[derive(Args)]
pub(in crate::commands) struct IdentifyOptions {
    #[command(flatten, next_help_heading = "Query options")]
    sources: SourcesArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
    /// Bypass read-only identification cache hits and query selected sources directly.
    #[arg(short = 'f', long, help_heading = "Query options")]
    force: bool,
    #[arg(
        short = 'p',
        long,
        value_name = "COUNT",
        help_heading = "Query options",
        help = help::inline(&rich!(
            "Maximum simultaneous file lookups (default: [10](primary)); results retain input order"
        ))
    )]
    parallelism: Option<NonZeroUsize>,
    #[command(flatten, next_help_heading = "Query options")]
    pub cache: QueryArgs,
    #[command(flatten, next_help_heading = "Output options")]
    columns: columns::ColumnArgs,
    /// Include one header row in Raw TSV output; ignored by Console.
    #[arg(short = 'H', long, help_heading = "Output options")]
    headers: bool,
}

impl IdentifyOptions {
    pub(in crate::commands) fn parallelism(&self) -> Option<usize> {
        self.parallelism.map(NonZeroUsize::get)
    }

    pub(in crate::commands) fn validate_sources(&self) -> Result<()> {
        self.sources.selected()?;
        self.mirror.mirror_overrides()?;
        Ok(())
    }
}

impl std::fmt::Debug for IdentifyOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IdentifyOptions")
            .field("sources", &self.sources)
            .field("mirror", &self.mirror)
            .field("force", &self.force)
            .field("parallelism", &self.parallelism)
            .field("columns", &self.columns)
            .finish()
    }
}

#[tracing::instrument(level = "debug", skip_all, err(level = "debug"))]
pub(in crate::commands) fn run(args: IdentifyArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    let paths = crate::commands::stdin::append(args.paths)?;
    ensure!(
        !paths.is_empty(),
        "provide file paths as arguments or one per stdin line"
    );
    args.options.validate_sources()?;
    let cache = if args.options.cache.no_cache {
        None
    } else {
        Some(
            args.cache_dir
                .map(|path| ModsCacheSelection::Directory { path })
                .unwrap_or(ModsCacheSelection::Default),
        )
    };
    let runtime = Runtime::new()?;
    let (executor, _, _) = runtime.block_on(ssh.create_executor(None))?;
    present(
        args.options,
        paths,
        Location::new(&executor, cache.as_ref()),
    )
}

pub(in crate::commands) fn run_selection_at(
    options: IdentifyOptions,
    scope: mcpm_backend::operations::mods::loading::ScopeInput,
    selection: mcpm_backend::operations::mods::loading::selection::SelectionInput,
    executor: &mcpm_exec::service::Executor,
) -> Result<()> {
    present_target(
        options,
        Target::Selection { scope, selection },
        Location::new(executor, None),
    )
}

fn present(options: IdentifyOptions, paths: Vec<PathBuf>, location: Location<'_>) -> Result<()> {
    ensure!(
        !paths.is_empty(),
        "provide file paths as arguments or one per stdin line"
    );
    present_target(
        options,
        Target::Paths {
            paths,
            cache: location.cache.cloned(),
        },
        location,
    )
}

fn present_target(options: IdentifyOptions, target: Target, location: Location<'_>) -> Result<()> {
    let sources = options.sources.selected()?;
    let mirror_overrides = options.mirror.mirror_overrides()?;
    let runtime = Runtime::new()?;
    let progress =
        crate::progress::Progress::new("Preparing file identification...", "Identifying files");
    let columns = options.columns.selected();
    let mut output = io::stdout().lock();
    let mut wrote_headers = false;
    let parallelism = options.parallelism();
    let force = options.force;
    runtime.block_on(async {
        let mut stream = location.executor.call::<Identify>(Input {
            target,
            sources,
            force,
            parallelism,
            mirror_overrides,
        }).await?;
        let mut paths = Vec::new();
        let mut buffered = Vec::new();
        let mut next = 0;
        let mut summary = None;
        let mut prepared = false;
        while let Some(event) = stream.next().await.transpose()? {
            match event {
                Event::Prepared { paths: resolved, diagnostics, .. } => {
                    ensure!(!prepared, "duplicate identification preparation");
                    prepared = true;
                    paths = resolved;
                    buffered = vec![None; paths.len()];
                    progress.set_total(paths.len());
                    for error in diagnostics {
                        progress.report(error.as_inner());
                    }
                }
                Event::Loading { .. } => {}
                Event::Item { indices, result } => {
                    ensure!(prepared, "missing identification preparation");
                    let result = result.map(Arc::new).map_err(Arc::new);
                    for index in indices {
                        ensure!(index < buffered.len(), "invalid identification result index");
                        if index >= next && buffered[index].is_none() {
                            buffered[index] = Some(result.clone());
                            progress.advance();
                        }
                    }
                    // Duplicate paths retain their input rows; fast later results never overtake them.
                    while next < buffered.len() {
                        let Some(result) = buffered[next].take() else { break };
                        match result {
                            Ok(result) => {
                                if !wrote_headers {
                                    output::headers(&mut output, &columns, options.headers)?;
                                    wrote_headers = true;
                                }
                                output::write_result(&mut output, next + 1, &paths[next], &result, &columns)?;
                                for error in result.errors() {
                                    progress.report(error.as_inner());
                                }
                            }
                            Err(error) => progress.report(error.as_inner()),
                        }
                        next += 1;
                    }
                    output.flush()?;
                }
                Event::Done(done) => summary = Some(done),
            }
        }
        ensure!(prepared, "missing identification preparation");
        ensure!(next == paths.len(), "missing identification file results");
        let summary = summary.ok_or_else(|| anyhow::anyhow!("missing identification completion"))?;
        ensure!(
            !summary.has_failures(),
            "identification failed for {} file(s), partially failed for {} file(s), with {} preparation failure(s) and {} selection failure(s)",
            summary.failed,
            summary.partial_failed,
            summary.preparation_failed,
            summary.selection_failed,
        );
        Ok(())
    })
}
