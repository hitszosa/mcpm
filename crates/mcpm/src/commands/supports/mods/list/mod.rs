//! Shared mod listing, identification diagnostics and terminal output.

use std::io::{self, Write};

use anyhow::{Context, Result};
use clap::Args;
use kacco::{
    config::MirrorOverrides,
    operations::mods::{
        list::{Event, Input, List},
        loading::selection::SelectedFile,
    },
};
use thiserror::Error;

use crate::{
    cli::mirror::MirrorArgs,
    commands::source_support::{SourcesArgs, identify::Location},
    output::{
        OutputFormat, TsvHeaderArgs, render_table,
        shared::mods::list::{ListColumnArgs, Output as ListOutput},
    },
    progress,
};

use super::source_path::PathArgs;
use filter::Filter;

mod columns;
mod filter;
mod rows;
mod tui;

#[derive(Args, Debug)]
pub(in crate::commands) struct ListDisplayArgs {
    /// Filter matching rows with the same expression used by the TUI Filter card.
    #[arg(short = 'F', long, value_name = "FILTER", help_heading = "Filter", long_help = filter::HELP)]
    filter: Option<Filter>,
    /// TUI only: maximum simultaneous source lookups; ignored by Console, TSV, and JSON.
    #[arg(
        short = 'P',
        long,
        value_name = "COUNT",
        help_heading = "Loading options"
    )]
    identify_parallelism: Option<std::num::NonZeroUsize>,
    #[command(flatten, next_help_heading = "Loading options")]
    sources: SourcesArgs,
    #[command(flatten)]
    mirror: MirrorArgs,
    /// Expand all branches in TUI; print every mod declaration in Console, TSV, and JSON. Console also lists ignored filenames.
    #[arg(short = 'E', long, help_heading = "Style options")]
    expanded: bool,
    /// Index layout: full indices or aligned first items with compact nesting and indented names.
    #[arg(
        long,
        value_enum,
        default_value = "flat",
        value_name = "TYPE",
        help_heading = "Style options"
    )]
    index_type: rows::IndexType,
    #[command(flatten)]
    header: TsvHeaderArgs,
    /// Override Console layout width; ignored by TUI, TSV, or JSON output.
    #[arg(long, value_name = "WIDTH", value_parser = clap::value_parser!(u16).range(1..), help_heading = "Style options")]
    width: Option<u16>,
    #[command(flatten)]
    columns: ListColumnArgs,
    #[command(flatten, next_help_heading = "Style options")]
    paths_output: PathArgs,
}

/// Shared TUI keybinding summary for `mods list` and `server mods list`.
pub(in crate::commands) fn tui_controls_help() -> kacco_rich::Rich {
    kacco_rich::rich!(
        "
        - `Up`/`Down`/`j`/`k`, `PageUp`/`PageDown`, `Home`/`End` navigate; `Left`/`Right` or `Space` expands or collapses one level; `e` expands all.
        - `f`/`F` opens Filter (`@name`, `@modid`, `@version`, `@file`, `@status`, `@loaders`; `Esc`/`Q` closes); `r` clears the active filter.
        - `Tab`/`Shift+Tab` switches cards; `c` copies the selected Details field; `Enter` opens files for a matched source Details field or toggles full details.
        - `i` views skipped files when present; `q`/`Esc` quits.
        "
    )
}

/// Shared mode summary for `mods list` and `server mods list`.
pub(in crate::commands) fn modes_help() -> kacco_rich::Rich {
    kacco_rich::rich!(
        "
        - [TUI](primary) (terminal default): browse, filter, and inspect mods; identifies outer JARs on configured sources (override with `--source`/`--sources`; default parallelism: `10`).
        - [Console](primary) (`--console`): prints an adaptive table on interactive terminals or unwrapped plain key-value blocks when piped; ignores `--source`/`--sources` and `--mirrors`/`--mirror-timeout`.
        - [TSV](primary) (`--tsv` or redirected stdout): 6 default / 7 selectable columns (`index`, `name`, `modid`, `version`, `filename`, `status`, `loaders`); `-H`/`--headers` prints column names and `-C`/`--columns`/`--column` selects columns.
        - [JSON](primary) (`--json`): JSON array of mod row objects (`index`, `name`, `modid`, `version`, `path`, `filename`, `source`, `status`, `loaders`, `failed_loaders`, `extra_declarations`, `error`).
        "
    )
}

/// File-host execution options are separate from local presentation options.
#[derive(Args, Debug)]
pub(in crate::commands) struct ListLoadingArgs {
    /// Maximum simultaneous outer-JAR inspections, locally or on the SSH host.
    #[arg(
        short = 'p',
        long,
        value_name = "COUNT",
        help_heading = "Loading options"
    )]
    parallelism: Option<std::num::NonZeroUsize>,
}
impl ListLoadingArgs {
    pub(in crate::commands) fn parallelism(&self) -> Option<std::num::NonZeroUsize> {
        self.parallelism
    }
}

type ListedFile = SelectedFile;

/// Acquisition totals stay independent of display filtering and declaration rows.
pub(in crate::commands) struct Counts {
    pub input_errors: usize,
    pub failed: usize,
    pub cache: Option<kacco::operations::mods::loading::scan::CacheSummary>,
}

/// Acquire from the selected Host, then render while its Executor remains alive for TUI queries.
pub(in crate::commands) fn run(
    mut input: Input,
    args: ListDisplayArgs,
    ssh: crate::ssh::SshArgs,
    format: OutputFormat,
) -> Result<()> {
    let interactive = format == OutputFormat::Tui;
    let selected_sources = if interactive {
        Some((
            args.sources.selected_described()?,
            args.mirror.mirror_overrides()?,
        ))
    } else {
        None
    };
    let runtime = crate::commands::execution::Runtime::new()?;
    let (executor, files, counts, source_loaders, hidden, cache, json_errors) =
        runtime.block_on(async {
            let executor = super::target::executor(&mut input.scope, ssh).await?;
            let mut stream = executor.call::<List>(input).await?;
            let progress = progress::Progress::new("Scanning mod directory...", "Identifying mods");
            let mut files = Vec::new();
            let mut json_errors = Vec::new();
            let mut completion = None;
            while let Some(event) = stream.next().await {
                anyhow::ensure!(completion.is_none(), "Mod list data after completion");
                match event? {
                    Event::Progress { completed, total } => {
                        if completed == 0 {
                            progress.set_total(total);
                        }
                        progress.set_position(completed);
                    }
                    Event::Error { error } => {
                        let error = error.into_inner();
                        if format == OutputFormat::Json {
                            json_errors.push(error);
                        } else {
                            progress.report(&error);
                        }
                    }
                    Event::File { file } => files.push(file),
                    Event::Done {
                        input_errors,
                        failed,
                        cache,
                        source_loaders,
                        hide_unrecognized,
                        cache_selection,
                    } => {
                        completion = Some((
                            Counts {
                                input_errors,
                                failed,
                                cache: Some(cache),
                            },
                            source_loaders,
                            hide_unrecognized,
                            cache_selection,
                        ));
                    }
                }
            }
            let (counts, source_loaders, hidden, cache) =
                completion.context("missing Mod list completion")?;
            Ok::<_, anyhow::Error>((
                executor,
                files,
                counts,
                source_loaders,
                hidden,
                cache,
                json_errors,
            ))
        })?;
    present_with_sources(
        format,
        files,
        hidden,
        args,
        counts,
        source_loaders,
        selected_sources,
        Location::new(&executor, cache.as_ref()),
        json_errors,
    )
}

/// Shared filtering, layout and summary for path-based and query-based listing.
#[tracing::instrument(level = "debug", skip_all, err(level = "debug"))]
#[expect(
    clippy::too_many_arguments,
    reason = "Explicit resolved format and JSON diagnostic buffer passed down for presentation"
)]
fn present_with_sources(
    format: OutputFormat,
    files: Vec<ListedFile>,
    hide_unrecognized: bool,
    args: ListDisplayArgs,
    counts: Counts,
    source_loaders: Vec<String>,
    selected_sources: Option<(
        Vec<(
            kacco::operations::mods::source::Configuration,
            kacco::operations::mods::source::Description,
        )>,
        MirrorOverrides,
    )>,
    location: Location<'_>,
    json_errors: Vec<anyhow::Error>,
) -> Result<()> {
    let Counts {
        input_errors,
        failed,
        cache,
    } = counts;
    let local_files = location.is_local();
    let interactive = format == OutputFormat::Tui;
    let formatted = format == OutputFormat::Console;
    tracing::debug!(
        mode = %format,
        local_files,
        files = files.len(),
        failed,
        input_errors,
        "Preparing mod list presentation"
    );
    let mut ignored = 0;
    let mut ignored_files = Vec::new();
    let mut ignored_filenames = Vec::new();
    let files: Vec<_> = files
        .into_iter()
        .filter(|listed| {
            let file = &listed.scanned.file;
            if hide_unrecognized
                && listed.scanned.failures.is_empty()
                && file.metadata.iter().all(|metadata| !metadata.has_mods())
            {
                tracing::debug!(path = %file.entry.path().display(), "Hiding unrecognized mod file");
                ignored += 1;
                if interactive {
                    ignored_files.push(file.entry.path().to_owned());
                } else if formatted && args.expanded {
                    ignored_filenames.push(file.entry.filename().to_owned());
                }
                false
            } else {
                true
            }
        })
        .collect();
    tracing::debug!(
        retained = files.len(),
        ignored,
        filter = ?args.filter.as_ref().map(Filter::as_str),
        "Applied mod list visibility constraints"
    );
    let columns = args.columns.selected();
    let width = args.width.map(usize::from);
    let options = rows::RowOptions {
        expanded: args.expanded,
        paths: &args.paths_output,
        index_type: args.index_type,
    };
    tracing::debug!(
        ?columns,
        ?width,
        expanded = args.expanded,
        index_type = ?args.index_type,
        "Selected mod list layout"
    );
    let presented = std::time::Instant::now();
    if interactive {
        let (sources, mirror_overrides) = match selected_sources {
            Some(pair) => pair,
            None => (
                args.sources.selected_described()?,
                args.mirror.mirror_overrides()?,
            ),
        };
        tracing::info!(
            files = files.len(),
            sources = sources.len(),
            "Opening mod list TUI"
        );
        tui::run(
            &files,
            &columns,
            options,
            &source_loaders,
            sources,
            mirror_overrides,
            args.identify_parallelism.map(std::num::NonZeroUsize::get),
            args.filter.unwrap_or_default(),
            tui::Summary {
                location,
                ignored,
                ignored_files: &ignored_files,
                input_errors,
                failed,
                cache,
            },
        )?;
    } else {
        let rows = if let Some(filter) = args
            .filter
            .as_ref()
            .filter(|filter| !filter.as_str().trim().is_empty())
        {
            // Search every declaration before applying the compact/expanded view.
            let settings = rows::RowOptions {
                expanded: true,
                ..options
            };
            let mut rows: Vec<_> = files
                .iter()
                .enumerate()
                .flat_map(|(index, file)| {
                    let mut matches = rows::for_file(file, index + 1, &settings)
                        .into_iter()
                        .filter(|row| filter.matches(row));
                    if options.expanded {
                        matches.collect::<Vec<_>>()
                    } else if let Some(mut first) = matches.next() {
                        first.record.extra_declarations = matches.count();
                        vec![first]
                    } else {
                        Vec::new()
                    }
                })
                .collect();
            rows::align(&mut rows);
            rows
        } else {
            rows::collect(&files, &options)
        };
        tracing::debug!(
            rows = rows.len(),
            files = files.len(),
            "Built and filtered mod list rows"
        );
        let list_rows: Vec<_> = rows.into_iter().map(rows::Row::into_list_row).collect();
        let output = ListOutput {
            rows: &list_rows,
            columns: &columns,
            width,
            ignored,
            ignored_filenames: &ignored_filenames,
            cache,
        };
        let mut stdout = io::stdout().lock();
        render_table(&mut stdout, &output, format, &columns, args.header.headers)
            .context("failed to write mod list")?;
        stdout.flush().context("failed to flush mod list")?;
    }

    tracing::debug!(
        files = files.len(),
        ignored,
        failed,
        input_errors,
        elapsed_ms = presented.elapsed().as_millis(),
        "Mod list presentation completed"
    );
    if input_errors > 0 || failed > 0 {
        let summary = ListError::FailedListing {
            input_paths: input_errors,
            mod_files: failed,
        };
        let error: anyhow::Error = if format == OutputFormat::Json {
            match crate::output::json::fold_errors(json_errors) {
                Some(folded) => folded.context(summary),
                None => summary.into(),
            }
        } else {
            summary.into()
        };
        return Err(if local_files {
            error
        } else {
            crate::diagnostics::RemoteError::wrap(error)
        });
    }
    Ok(())
}

#[derive(Debug, Error)]
enum ListError {
    #[error(
        "failed to list mods: {input_paths} input path error(s), {mod_files} failed mod file(s)"
    )]
    FailedListing {
        input_paths: usize,
        mod_files: usize,
    },
}
