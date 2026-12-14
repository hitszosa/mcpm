//! Multi-backup verification policy with shared literal path input and library validation.

use std::{
    io::{self, Write},
    num::NonZeroUsize,
    path::PathBuf,
};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::backup::{Verify, VerifyEvent, VerifyInput};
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
            shared::{FileProgress, write_stage_done},
            verify::{self as verify_out, VerifyColumn},
        },
        tsv::write_columns_header,
    },
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Input",
        &rich!(
            "
            - Supply backup directory paths as arguments, one per nonblank stdin line, or both (at least one path is required).
            - Stdin paths are literal (spaces are preserved and shell quotes are not interpreted) and deduplicated in first-seen order.
            "
        ),
    )
    .section(
        "Verification",
        &rich!(
            "
            - Checks manifest format, checksum, complete `data/` file set, file sizes, and full BLAKE3 hashes without extracting or applying files.
            - Checks self-contained integrity without opening a cache: nonempty manifest-only backups fail because `data/` files are missing (even if `apply` could restore them from cache). Empty manifests do not require `data/`.
            - Backups run sequentially and continue after failures; `-p`/`--parallelism` limits concurrent files within each backup (default: `10`). Any failure writes the full report to stdout and exits `1`.
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): per-backup status, file count, total size (including manifest), and checksum; `--details` adds per-file fields.
            - [TSV](primary) (`--tsv` or redirected stdout): 5 default columns (`backup`, `status`, `files`, `size`, `checksum`), optional `manifest_size` and `error`, one row per backup in input order; unavailable fields are blank on failure. `-H`/`--headers` prints column names and `--columns`/`--column` select columns.
            - [JSON](primary) (`--json`): JSON array of per-backup objects (`backup`, `status`, `file_count`, `manifest_size`, `size`, `checksum`, `files`, `error`); batch failures embed structured `error` in stdout with empty stderr.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct VerifyArgs {
    /// Backup directories; redirected stdin appends one directory per nonblank line.
    #[arg(value_name = "BACKUP", num_args = 0..)]
    backups: Vec<PathBuf>,
    /// Maximum concurrent files within each backup; use 1 for sequential processing.
    #[arg(short = 'p', long, value_name = "COUNT")]
    parallelism: Option<NonZeroUsize>,
    #[command(flatten)]
    display: DetailsTsvArgs<VerifyColumn>,
}

pub(super) async fn run(args: VerifyArgs, context: &super::Context) -> Result<CommandOutcome> {
    let format = output::resolve("mods backup verify", verify_out::MODE)?;
    let columns = args.display.tsv.selected(VerifyColumn::DEFAULTS);
    let backups = input::directories(args.backups)?;
    let mut stream = context
        .executor()
        .await?
        .call::<Verify>(VerifyInput {
            backups,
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
            VerifyEvent::Progress(event) => {
                let event: Event = event.into();
                progress.event(event);
                if let Event::StageDone(stage) = event
                    && format == OutputFormat::Console
                {
                    write_stage_done(&mut out, stage, output::console_mode())?;
                }
            }
            VerifyEvent::Item { path, result } => {
                progress.clear();
                match format {
                    OutputFormat::Json => {
                        let stored = match result {
                            Ok(verified) => (path, Some(verified), None),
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
                        let entry = verify_out::Entry {
                            path: &path,
                            verified: result.as_ref().ok(),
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
                        let entry = verify_out::Entry {
                            path: &path,
                            verified: result.as_ref().ok(),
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
            VerifyEvent::Finished { failed: count } => failed = Some(count),
        }
    }

    progress.clear();
    let failed = failed.context("backup verification ended without a summary")?;
    if format == OutputFormat::Json {
        let entries: Vec<_> = collected
            .iter()
            .map(|(path, verified, error_json)| verify_out::Entry {
                path,
                verified: verified.as_ref(),
                error: None,
                error_json: error_json.clone(),
            })
            .collect();
        let report = verify_out::Output {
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
