//! Content-only batch verification with optional cleanup, progress and final statistics.

use std::io::{self, Write};

use anyhow::{Context, Result};
use clap::Args;
use kacco::operations::cache::{ContentStatus, Verify, VerifyEvent, VerifyInput};
use kacco_rich::rich;

use super::{batch::Parallelism, input::Inputs};
use crate::{
    commands::CommandOutcome,
    help::{self, Help},
    output::{
        self, OutputFormat, ToConsole, TsvArgs,
        cache::verify::{self, ItemRow, Output, Summary, VerifyColumn},
    },
    progress::Progress,
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Selection & Parallelism",
        &rich!(
            "
            - `HASH` arguments and redirected stdin are combined (one complete BLAKE3 per nonblank line) and verified sequentially.
            - `--all` verifies the complete inventory in BLAKE3 order (including orphan metadata and invalid content types) with bounded `--parallelism` (default [10](primary); use `1` for sequential). Empty `--all` succeeds.
            - Results retain selection order.
            "
        ),
    );
    help.section(
        "Verification & Cleanup",
        &rich!(
            "
            - Checks content against BLAKE3; `--structure-only` checks only that content is a regular file. Named metadata is never read or validated.
            - Only `unavailable` and `not_found` entries are emitted unless `--details` is set.
            - Every selected entry is checked even after errors; `--autoremove` removes failed entries and their metadata while keeping exported copies and hard links ([refused on stash caches](warning)).
            - On any verification failure, writes the full report to stdout and exits with code `1`, including failures whose entries were removed.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache verify --all`
            - `{tools} cache verify --all --structure-only --details`
            - `{tools} cache verify --all --autoremove --parallelism 4`
            - `{tools} cache verify --all --tsv -H --columns blake3,status,reason,removal`
            - `{tools} cache verify --all --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): progress on stderr; verified entries and final summary on stdout.
            - [TSV](primary) (redirected stdout default, or `--tsv`): tab-separated `blake3`, `status`, `reason` (optional `removal`); supports `-H`/`--headers` and `--columns`/`--column`; summary and errors go to stderr.
            - [JSON](primary) (`--json`): structured verification report object on stdout (0 bytes on stderr even on item failures).
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct VerifyArgs {
    #[command(flatten)]
    inputs: Inputs,
    #[command(flatten)]
    parallelism: Parallelism,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Check content structure without calculating its BLAKE3 hash"
        ))
    )]
    structure_only: bool,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Show every verification result, including `available` entries (Console, TSV, JSON)"
        ))
    )]
    details: bool,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Remove entries that fail verification, including their associated metadata"
        ))
    )]
    autoremove: bool,
    #[command(flatten)]
    tsv: TsvArgs<VerifyColumn>,
}

pub(super) async fn run(
    args: VerifyArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let inputs = args.inputs.read()?;
    let parallelism = args.parallelism.selected(inputs.is_all());
    let columns = args.tsv.selected(VerifyColumn::DEFAULTS);
    let mut stream = context
        .executor()
        .await?
        .call::<Verify>(VerifyInput {
            cache: context.cache.clone(),
            selection: inputs.into(),
            parallelism,
            structure_only: args.structure_only,
            autoremove: args.autoremove,
        })
        .await?;
    let progress = Progress::new("Selecting cache entries...", "Verifying cached mods");
    let console_mode = output::console_mode();
    if context.format == OutputFormat::Tsv {
        verify::write_tsv_header(out, args.tsv.headers(), &columns)?;
    }
    let mut json_items = Vec::new();
    let mut summary = None;
    while let Some(event) = stream.next().await {
        match event? {
            VerifyEvent::Selected { total } => progress.set_total(total),
            VerifyEvent::Item(item) => {
                match context.format {
                    OutputFormat::Json => {
                        if args.details || item.status != ContentStatus::Available {
                            json_items.push(item);
                        }
                    }
                    OutputFormat::Console | OutputFormat::Tsv => {
                        if let Some(error) = &item.error {
                            progress.report(error.as_inner());
                        }
                        if let Some(Err(error)) = &item.removal {
                            progress.report(error.as_inner());
                        }
                        if args.details || item.status != ContentStatus::Available {
                            progress.suspend(|| -> Result<()> {
                                match context.format {
                                    OutputFormat::Console => {
                                        ItemRow { item: &item }.to_console(out, console_mode)?;
                                    }
                                    OutputFormat::Tsv => {
                                        verify::write_item_tsv_row(out, &item, &columns)?;
                                    }
                                    OutputFormat::Json | OutputFormat::Tui => {
                                        unreachable!("handled above")
                                    }
                                }
                                out.flush().context("failed to flush verification results")
                            })?;
                        }
                    }
                    OutputFormat::Tui => unreachable!("cache verify does not support TUI"),
                }
                progress.advance();
            }
            VerifyEvent::Finished(result) => summary = Some(result),
        }
    }
    drop(progress);
    let summary = summary.context("cache verification ended without a summary")?;
    match context.format {
        OutputFormat::Json => {
            output::json::write_value(
                out,
                &Output {
                    structure_only: args.structure_only,
                    autoremove: args.autoremove,
                    summary: &summary,
                    entries: &json_items,
                },
            )?;
            out.flush().context("failed to flush verification results")?;
        }
        OutputFormat::Console => {
            Summary { summary: &summary }.to_console(out, console_mode)?;
            out.flush().context("failed to flush verification results")?;
        }
        OutputFormat::Tsv => {
            Summary { summary: &summary }
                .write_stderr(&mut io::stderr().lock(), output::stderr_console_mode())?;
        }
        OutputFormat::Tui => unreachable!("cache verify does not support TUI"),
    }
    Ok(if summary.failed == 0 {
        CommandOutcome::Completed
    } else {
        CommandOutcome::Exited(1)
    })
}
