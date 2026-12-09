//! Multi-directory checksum dispatch with shared input and presentation policies.

use std::{
    io::{self, Write},
    num::NonZeroUsize,
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::backup::{Checksum, ChecksumEvent, ChecksumInput};
use kacco_lib::local::mcmod::backup::Event;
use kacco_rich::rich;

use super::{DetailsTsvArgs, input};
use crate::{
    commands::CommandOutcome,
    diagnostics,
    help::Help,
    output::{
        self, OutputFormat, json,
        mods::backup::{
            checksum::{self as checksum_out, ChecksumColumn},
            shared::{FileProgress, write_stage_done},
        },
        tsv::write_columns_header,
    },
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Input & Behavior",
        &rich!(
            "
            - Supply directories as positional arguments, one per nonblank stdin line, or both (at least one is required). Stdin paths are literal and deduplicated in first-seen order.
            - Recursively hashes every regular file using backup checksum rules (empty directories are omitted; symbolic links and special files are rejected) without writing a backup or opening a cache.
            - Directories run sequentially and continue after failures; `-p`/`--parallelism` limits concurrent files within each directory (default: `10`). Any failure exits `1`.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): prints directory, status, checksum, file count, and total content size; `--details` adds per-file fields.
            - [TSV](primary) (`--tsv` or redirected stdout): 2 default columns (`directory`, `checksum`), optional `status`, `files`, `size`, and `error`, one row per directory; failed directories emit blank unavailable columns. `-H`/`--headers` prints column names and `--columns`/`--column` select columns.
            - [JSON](primary) (`--json`): JSON array of per-directory objects (`directory`, `status`, `checksum`, `file_count`, `size`, `files`, `error`); batch failures embed structured `error` in stdout with empty stderr.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct ChecksumArgs {
    /// Directories; redirected stdin appends one directory per nonblank line.
    #[arg(value_name = "DIRECTORY", num_args = 0..)]
    directories: Vec<PathBuf>,
    /// Maximum concurrent files within each directory; use 1 for sequential processing.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    #[command(flatten)]
    display: DetailsTsvArgs<ChecksumColumn>,
}

pub(super) async fn run(args: ChecksumArgs, context: &super::Context) -> Result<CommandOutcome> {
    let format = output::resolve("mods backup checksum", checksum_out::MODE)?;
    let columns = args.display.tsv.selected(ChecksumColumn::DEFAULTS);
    let directories = input::directories(args.directories)?;
    let mut stream = context
        .executor()
        .await?
        .call::<Checksum>(ChecksumInput {
            directories,
            parallelism: args.parallelism,
        })
        .await?;

    let mut out = io::stdout().lock();
    let mut progress = FileProgress::default();
    let mut collected = Vec::new();
    let mut failed = None;
    let mut first = true;

    while let Some(event) = stream.next().await {
        match event? {
            ChecksumEvent::Progress(event) => {
                let event: Event = event.into();
                progress.event(event);
                if let Event::StageDone(stage) = event
                    && format == OutputFormat::Console
                {
                    write_stage_done(&mut out, stage, output::console_mode())?;
                }
            }
            ChecksumEvent::Item { path, result } => {
                progress.clear();
                match format {
                    OutputFormat::Json => {
                        let stored = match result {
                            Ok(computed) => (path, Some(computed), None),
                            Err(error) => {
                                let inner = error.into_inner();
                                crate::logging::record_error(&inner);
                                let err_json = diagnostics::to_error_json(&inner);
                                (path, None, Some(err_json))
                            }
                        };
                        collected.push(stored);
                    }
                    OutputFormat::Console => {
                        let inner_err = result.as_ref().err().map(|e| e.as_inner());
                        let entry = checksum_out::Entry {
                            path: &path,
                            computed: result.as_ref().ok(),
                            error: inner_err,
                            error_json: None,
                        };
                        entry.write_console(
                            &mut out,
                            output::console_mode(),
                            args.display.details,
                            first,
                        )?;
                        first = false;
                        out.flush()?;
                        if let Err(error) = result {
                            diagnostics::error(&error.into_inner());
                        }
                    }
                    OutputFormat::Tsv => {
                        if first {
                            write_columns_header(&mut out, args.display.tsv.headers(), &columns)?;
                            first = false;
                        }
                        let inner_err = result.as_ref().err().map(|e| e.as_inner());
                        let entry = checksum_out::Entry {
                            path: &path,
                            computed: result.as_ref().ok(),
                            error: inner_err,
                            error_json: None,
                        };
                        entry.write_tsv_row(&mut out, &columns)?;
                        out.flush()?;
                        if let Err(error) = result {
                            diagnostics::error(&error.into_inner());
                        }
                    }
                    OutputFormat::Tui => unreachable!("rejected by ModeSpec"),
                }
            }
            ChecksumEvent::Finished { failed: count } => failed = Some(count),
        }
    }

    progress.clear();
    let failed = failed.context("directory checksums ended without a summary")?;
    if format == OutputFormat::Json {
        let entries: Vec<_> = collected
            .iter()
            .map(|(path, computed, error_json)| checksum_out::Entry {
                path,
                computed: computed.as_ref(),
                error: None,
                error_json: error_json.clone(),
            })
            .collect();
        let report = checksum_out::Output {
            items: &entries,
            details: false,
        };
        json::write_value(&mut out, &report)?;
        out.flush()?;
    }

    Ok(if failed == 0 {
        CommandOutcome::Completed
    } else {
        CommandOutcome::Exited(1)
    })
}
