//! Delete a selected batch after backend HEAD protection, retaining per-input failure identity.

use std::io::Write;

use anyhow::{Result, ensure};
use clap::builder::StyledStr;
use mcpm_backend::operations::server::stash::{Delete, DeleteInput};
use mcpm_rich::rich;

use super::{Context, input, query};
use crate::{display::stash, help::Help};

pub(super) async fn run(
    args: DeleteArgs,
    context: &Context,
    mut out: &mut impl Write,
) -> Result<()> {
    let selectors = args.selection.read()?;
    let results = context
        .executor
        .call::<Delete>(DeleteInput {
            path: context.path.clone(),
            selectors,
        })
        .await?;
    let mut failures = 0;
    for (index, deletion) in results.into_iter().enumerate() {
        let label = input::label(&deletion.selector);
        match deletion.result {
            Ok(stash) => stash::operation(
                &mut out,
                "delete",
                Some(&stash),
                &label,
                "deleted",
                context.headers && index == 0,
            )?,
            Err(error) => {
                query::report(error, &mut failures);
                stash::operation(
                    &mut out,
                    "delete",
                    None,
                    &label,
                    "failed",
                    context.headers && index == 0,
                )?;
            }
        }
    }
    ensure!(failures == 0, "{failures} stash deletions failed");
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
            - Deletes selected snapshots while preserving `mods/` and the server-local content cache.
            - Selecting `HEAD` refuses the entire batch before any snapshot is deleted.
            - Removes each backup before its index record; missing backups still permit index cleanup, and partial failures remain retryable.
            - [Deletes immediately without extra confirmation](warning); there is no `--force` option.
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
pub(super) struct DeleteArgs {
    #[command(flatten)]
    selection: input::Multiple,
}
