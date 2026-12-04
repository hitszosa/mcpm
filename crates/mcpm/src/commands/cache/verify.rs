//! Content-only batch verification with optional cleanup, progress and final statistics.

use super::{batch::Parallelism, input::Inputs};
use anyhow::{Context, Result, ensure};
use clap::Args;
use mcpm_backend::operations::cache::{ContentStatus, Verify, VerifyEvent, VerifyInput};
use mcpm_rich::rich;
use std::io::{self, Write};

use crate::{
    display::{cache::operations, console::ConsoleWriter},
    help::{self, Help},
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
            - Only `unavailable` and `not_found` entries are printed unless `--details` is set.
            - Every selected entry is checked even after errors; `--autoremove` removes failed entries and their metadata while keeping exported copies and hard links ([refused on stash caches](warning)).
            - Exits non-zero on any verification failure, including failures whose entries were removed.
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
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): progress and summary statistics on stderr.
            - [Raw](primary) (TSV; `--raw` or redirected stdout): `--headers` adds a header when rows are emitted; summary and errors go to stderr.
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
            "Show every verification result, including `available` entries (Console and Raw)"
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
}

pub(super) async fn run(
    args: VerifyArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<()> {
    let inputs = args.inputs.read()?;
    let parallelism = args.parallelism.selected(inputs.is_all());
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
    let mut first = true;
    let mut summary = None;
    while let Some(event) = stream.next().await {
        match event? {
            VerifyEvent::Selected { total } => progress.set_total(total),
            VerifyEvent::Item(item) => {
                if let Some(error) = item.error {
                    progress.report(&error.into_inner());
                }
                if let Some(Err(error)) = item.removal {
                    progress.report(&error.into_inner());
                }
                if args.details || item.status != ContentStatus::Available {
                    progress.suspend(|| -> Result<()> {
                        operations::verification(
                            out,
                            item.id,
                            item.status.as_str(),
                            "",
                            context.headers && first,
                        )?;
                        out.flush().context("failed to flush verification results")
                    })?;
                    first = false;
                }
                progress.advance();
            }
            VerifyEvent::Finished(result) => summary = Some(result),
        }
    }
    drop(progress);
    let summary = summary.context("cache verification ended without a summary")?;
    operations::verification_summary(&mut ConsoleWriter::new(&mut io::stderr().lock()), &summary)?;
    ensure!(
        summary.failed == 0,
        "{} cache entries failed verification",
        summary.failed
    );
    Ok(())
}
