//! Present sequential host verification and report independent failures without interrupting later items.

use std::io::Write;

use anyhow::Result;
use clap::builder::StyledStr;
use kacco::operations::server::stash::{Verify, VerifyEvent, VerifyInput};
use kacco_rich::rich;

use super::{Context, input, options::WorkArgs};
use crate::{
    commands::CommandOutcome,
    help::Help,
    logging,
    output::{
        self, OutputFormat,
        server::stash::{shared::FileProgress, verify as stash_verify},
    },
};

pub(super) async fn run(
    verify: VerifyArgs,
    context: &Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let selectors = verify.selection.read()?;
    let mut stream = context
        .executor
        .call::<Verify>(VerifyInput {
            path: context.path.clone(),
            selectors,
            parallelism: verify.work.parallelism,
        })
        .await?;
    let mut progress = FileProgress::default();
    let mode = output::console_mode();
    let mut head_failed = false;
    let mut head_reported = false;
    let mut head_error = None;
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut items = Vec::new();
    while let Some(event) = stream.next().await {
        match event? {
            VerifyEvent::Progress(event) => progress.event(event),
            VerifyEvent::HeadFailed(error) => {
                progress.clear();
                let inner = error.into_inner();
                logging::record_error(&inner);
                head_failed = true;
                match context.format {
                    OutputFormat::Console => {
                        stash_verify::write_head_console(out, mode, Some(&inner))?;
                        head_reported = true;
                    }
                    OutputFormat::Json => head_error = Some(inner),
                    OutputFormat::Tsv | OutputFormat::Tui => unreachable!(),
                }
            }
            VerifyEvent::Item { selector, result } => {
                progress.clear();
                let outcome = match result {
                    Ok(snapshot) => {
                        passed += 1;
                        Ok(snapshot)
                    }
                    Err(error) => {
                        let inner = error.into_inner();
                        logging::record_error(&inner);
                        failed += 1;
                        Err(inner)
                    }
                };
                let item = stash_verify::Item { selector, outcome };
                match context.format {
                    OutputFormat::Console => {
                        if !head_reported {
                            stash_verify::write_head_console(out, mode, None)?;
                            head_reported = true;
                        }
                        stash_verify::write_item_console(out, mode, &item)?;
                    }
                    OutputFormat::Json => items.push(item),
                    OutputFormat::Tsv | OutputFormat::Tui => unreachable!(),
                }
            }
        }
    }
    progress.clear();
    match context.format {
        OutputFormat::Console => {
            if !head_reported {
                stash_verify::write_head_console(out, mode, None)?;
            }
            stash_verify::write_summary_console(
                out,
                mode,
                passed + failed,
                passed,
                failed,
                head_failed,
            )?;
        }
        OutputFormat::Json => {
            let model = stash_verify::Output {
                head_error: head_error.as_ref(),
                items: &items,
            };
            output::json::write_value(out, &model)?;
        }
        OutputFormat::Tsv | OutputFormat::Tui => unreachable!(),
    }
    Ok(if head_failed || failed > 0 {
        CommandOutcome::Exited(1)
    } else {
        CommandOutcome::Completed
    })
}

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "Accepts repeated `--name`/`--id`, comma-separated `--names`/`--ids`, and typed stdin (`--input name` or `--input id`)."
        ),
    );
    help.section(
        "Behavior",
        &rich!(
            "
            - Checks each snapshot's manifest, file set, sizes, and full BLAKE3 hashes without modifying files, `HEAD`, or comparing current `mods/`.
            - Resolves cached backup files from the server-local stash cache; never initializes a missing cache or falls back to the global cache.
            - Failures do not stop later selections; any failure writes the full report to stdout with 0 bytes on stderr and exits `1`.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (TTY and non-TTY default): `HEAD` check, per-snapshot status, inline verification failure evidence, and summary on stdout.
            - [JSON](primary) (`--json`): JSON array of per-target objects (`target`, `target_type`, `status`, snapshot fields, and embedded `error`; corrupted `HEAD` appears first with `target_type: \"head\"`).
            "
        ),
    );
    help.finish()
}

#[derive(Debug, clap::Args)]
#[command(after_help = after_help())]
pub(super) struct VerifyArgs {
    #[command(flatten)]
    work: WorkArgs,
    #[command(flatten, next_help_heading = "Selection options")]
    selection: input::Multiple,
}
