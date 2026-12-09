//! Source-identification CLI options and ordered presentation of the Host result stream.

use std::{
    io::{self, Write},
    num::NonZeroUsize,
    path::PathBuf,
    sync::Arc,
};

use anyhow::{Result, ensure};
use clap::Args;
use kacco::operations::mods::source::identify::{Event, Identify, Input, Target};
use kacco_lib::local::cache::mods::ModsCacheSelection;
use kacco_rich::rich;

use super::SourcesArgs;
use crate::{
    cli::mirror::MirrorArgs,
    commands::{CommandOutcome, execution::Runtime, supports::mods::reuse::QueryArgs},
    help::{self, Help},
    output::{
        self as output_mode, OUTPUT_OPTIONS_HEADING, OutputFormat, ToConsole, ToTsv,
        json as json_output,
        shared::source::identify::{
            self as identify_contract, ItemEntry, ItemOutcome, ResultView, SourceRecord,
        },
        tsv::write_columns_header,
    },
};

mod columns;
mod model;
pub(in crate::commands) use model::Location;

pub(in crate::commands) fn resolve_format() -> Result<OutputFormat> {
    Ok(output_mode::resolve(
        "mods source identify",
        identify_contract::MODE,
    )?)
}

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Input & Sources",
        &rich!(
            "
            - Paths are literal file paths on the selected host (supports `--ssh`); file reads, cache lookups, and source requests run there. Redirected stdin appends one path per line.
            - Without `--source`/`--sources`, configured default sources are queried concurrently and printed in source order.
            - Unmatched files are reported as `unmatched`; preparation or source failures exit `1` while preserving available matches.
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
            - `{tools} mods source identify --json ./mods/create.jar`

            `{tools} mods source identify --tsv -H ./mods/create.jar --columns path,source,project,id,status,query_status,cache_coverage,origin`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): grouped fields; `-C`/`--columns`/`--column` filter fields.
            - [TSV](primary) (`--tsv` or redirected stdout): tab-separated rows; `-H`/`--headers` prints column names, `-C`/`--columns`/`--column` select columns, and optional columns `query_status`, `cache_coverage`, and `origin` report lookup details.
            - [JSON](primary) (`--json`): JSON object containing `summary`, `diagnostics`, and per-file `items` with nested `sources` matches and hashes.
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
    #[command(flatten)]
    columns: columns::ColumnArgs,
    /// Include one header row in TSV output; ignored by Console and JSON.
    #[arg(short = 'H', long, help_heading = OUTPUT_OPTIONS_HEADING)]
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
pub(in crate::commands) fn run(
    args: IdentifyArgs,
    ssh: crate::ssh::SshArgs,
) -> Result<CommandOutcome> {
    let format = resolve_format()?;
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
        format,
        args.options,
        paths,
        Location::new(&executor, cache.as_ref()),
    )
}

pub(in crate::commands) fn run_selection_at(
    format: OutputFormat,
    options: IdentifyOptions,
    scope: kacco::operations::mods::loading::ScopeInput,
    selection: kacco::operations::mods::loading::selection::SelectionInput,
    executor: &kacco_exec::service::Executor,
) -> Result<CommandOutcome> {
    present_target(
        format,
        options,
        Target::Selection { scope, selection },
        Location::new(executor, None),
    )
}

fn present(
    format: OutputFormat,
    options: IdentifyOptions,
    paths: Vec<PathBuf>,
    location: Location<'_>,
) -> Result<CommandOutcome> {
    ensure!(
        !paths.is_empty(),
        "provide file paths as arguments or one per stdin line"
    );
    present_target(
        format,
        options,
        Target::Paths {
            paths,
            cache: location.cache.cloned(),
        },
        location,
    )
}

fn present_target(
    format: OutputFormat,
    options: IdentifyOptions,
    target: Target,
    location: Location<'_>,
) -> Result<CommandOutcome> {
    let sources = options.sources.selected()?;
    let mirror_overrides = options.mirror.mirror_overrides()?;
    let runtime = Runtime::new()?;
    let progress =
        crate::progress::Progress::new("Preparing file identification...", "Identifying files");
    let columns = options.columns.selected();
    let mut output = io::stdout().lock();
    let mut wrote_headers = false;
    let mut json_diagnostics = Vec::new();
    let mut json_items: Vec<ItemEntry> = Vec::new();
    let parallelism = options.parallelism();
    let force = options.force;
    runtime.block_on(async {
        let mut stream = location
            .executor
            .call::<Identify>(Input {
                target,
                sources,
                force,
                parallelism,
                mirror_overrides,
            })
            .await?;
        let mut paths = Vec::new();
        let mut buffered = Vec::new();
        let mut next = 0;
        let mut summary = None;
        let mut prepared = false;
        while let Some(event) = stream.next().await.transpose()? {
            match event {
                Event::Prepared {
                    paths: resolved,
                    diagnostics,
                    ..
                } => {
                    ensure!(!prepared, "duplicate identification preparation");
                    prepared = true;
                    paths = resolved;
                    buffered = vec![None; paths.len()];
                    progress.set_total(paths.len());
                    for error in diagnostics {
                        if format == OutputFormat::Json {
                            crate::logging::record_error(error.as_inner());
                            json_diagnostics
                                .push(crate::diagnostics::to_error_json(error.as_inner()));
                        } else {
                            progress.report(error.as_inner());
                        }
                    }
                }
                Event::Loading { .. } => {}
                Event::Item { indices, result } => {
                    ensure!(prepared, "missing identification preparation");
                    let result = result.map(Arc::new).map_err(Arc::new);
                    for index in indices {
                        ensure!(
                            index < buffered.len(),
                            "invalid identification result index"
                        );
                        if index >= next && buffered[index].is_none() {
                            buffered[index] = Some(result.clone());
                            progress.advance();
                        }
                    }
                    // Duplicate paths retain their input rows; fast later results never overtake them.
                    while next < buffered.len() {
                        let Some(result) = buffered[next].take() else {
                            break;
                        };
                        match result {
                            Ok(result) => {
                                if format == OutputFormat::Json {
                                    for error in result.errors() {
                                        crate::logging::record_error(error.as_inner());
                                    }
                                    let sources = result
                                        .sources
                                        .iter()
                                        .map(|source| {
                                            SourceRecord::from_backend(
                                                source,
                                                crate::diagnostics::to_error_json,
                                            )
                                        })
                                        .collect();
                                    json_items.push(ItemEntry {
                                        index: next + 1,
                                        path: paths[next].clone(),
                                        outcome: ItemOutcome::Resolved {
                                            query_status: result.status(),
                                            cache_coverage: result.cache_coverage(),
                                            sources,
                                        },
                                    });
                                } else {
                                    let view = ResultView {
                                        index: next + 1,
                                        path: &paths[next],
                                        result: &result,
                                        columns: &columns,
                                    };
                                    if format == OutputFormat::Tsv {
                                        if !wrote_headers {
                                            write_columns_header(
                                                &mut output,
                                                options.headers,
                                                &columns,
                                            )?;
                                            wrote_headers = true;
                                        }
                                        view.to_tsv(&mut output, &columns, false)?;
                                    } else {
                                        view.to_console(&mut output, output_mode::console_mode())?;
                                    }
                                    for error in result.errors() {
                                        progress.report(error.as_inner());
                                    }
                                }
                            }
                            Err(error) => {
                                if format == OutputFormat::Json {
                                    crate::logging::record_error(error.as_inner());
                                    json_items.push(ItemEntry {
                                        index: next + 1,
                                        path: paths[next].clone(),
                                        outcome: ItemOutcome::Failed(
                                            crate::diagnostics::to_error_json(error.as_inner()),
                                        ),
                                    });
                                } else {
                                    progress.report(error.as_inner());
                                }
                            }
                        }
                        next += 1;
                    }
                    if format != OutputFormat::Json {
                        output.flush()?;
                    }
                }
                Event::Done(done) => summary = Some(done),
            }
        }
        drop(progress);
        ensure!(prepared, "missing identification preparation");
        ensure!(next == paths.len(), "missing identification file results");
        let summary = summary.ok_or_else(|| anyhow::anyhow!("missing identification completion"))?;
        if format == OutputFormat::Json {
            let has_failures = summary.has_failures();
            let report = identify_contract::Output {
                summary,
                diagnostics: json_diagnostics,
                items: json_items,
            };
            json_output::write_value(&mut output, &report)?;
            output.flush()?;
            return Ok(if has_failures {
                CommandOutcome::Exited(1)
            } else {
                CommandOutcome::Completed
            });
        } else if format == OutputFormat::Tsv && !wrote_headers && !summary.has_failures() {
            write_columns_header(&mut output, options.headers, &columns)?;
            output.flush()?;
        }
        ensure!(
            !summary.has_failures(),
            "identification failed for {} file(s), partially failed for {} file(s), with {} preparation failure(s) and {} selection failure(s)",
            summary.failed,
            summary.partial_failed,
            summary.preparation_failed,
            summary.selection_failed,
        );
        Ok(CommandOutcome::Completed)
    })
}
