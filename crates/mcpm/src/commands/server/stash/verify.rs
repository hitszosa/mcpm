//! Present sequential host verification and report independent failures without interrupting later items.

use std::io::Write;

use anyhow::{Result, ensure};
use clap::builder::StyledStr;
use mcpm_backend::operations::server::stash::{Verify, VerifyEvent, VerifyInput};
use mcpm_rich::rich;

use super::{Context, input, options::WorkArgs, query};
use crate::{
    display::stash::{self, FileProgress},
    help::Help,
};

pub(super) async fn run(
    verify: VerifyArgs,
    context: &Context,
    mut out: &mut impl Write,
) -> Result<()> {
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
    let mut failures = 0;
    let mut printed = false;
    while let Some(event) = stream.next().await {
        match event? {
            VerifyEvent::Progress(event) => progress.event(event),
            VerifyEvent::HeadFailed(error) => {
                progress.clear();
                query::report(error, &mut failures);
            }
            VerifyEvent::Item { selector, result } => {
                progress.clear();
                let label = input::label(&selector);
                match result {
                    Ok(snapshot) => stash::operation(
                        &mut out,
                        "verify",
                        Some(&snapshot),
                        &label,
                        "valid",
                        context.headers && !printed,
                    )?,
                    Err(error) => {
                        query::report(error, &mut failures);
                        stash::operation(
                            &mut out,
                            "verify",
                            None,
                            &label,
                            "failed",
                            context.headers && !printed,
                        )?;
                    }
                }
                printed = true;
            }
        }
    }
    progress.clear();
    ensure!(failures == 0, "{failures} stash checks failed");
    Ok(())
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
            - Failures do not stop later selections; any failure exits non-zero.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!("Console; Raw TSV with `--raw` or redirected stdout (`--headers` adds column names)."),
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
