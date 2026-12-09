//! Delete a selected batch after backend HEAD protection, retaining per-input failure identity.

use std::io::Write;

use anyhow::Result;
use clap::builder::StyledStr;
use kacco::operations::server::stash::{Delete, DeleteInput};
use kacco_rich::rich;

use super::{Context, input};
use crate::{
    commands::CommandOutcome,
    help::Help,
    logging,
    output::{self, server::stash::delete as stash_delete},
};

pub(super) async fn run(
    args: DeleteArgs,
    context: &Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let selectors = args.selection.read()?;
    let results = context
        .executor
        .call::<Delete>(DeleteInput {
            path: context.path.clone(),
            selectors,
        })
        .await?;
    let mut has_failures = false;
    let mut items = Vec::with_capacity(results.len());
    for deletion in results {
        let outcome = match deletion.result {
            Ok(stash) => Ok(stash),
            Err(error) => {
                let inner = error.into_inner();
                logging::record_error(&inner);
                has_failures = true;
                Err(inner)
            }
        };
        items.push(stash_delete::Item {
            selector: deletion.selector,
            outcome,
        });
    }
    let model = stash_delete::Output { items: &items };
    output::render_console_json(out, &model, context.format)?;
    Ok(if has_failures {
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
            - Deletes selected snapshots while preserving `mods/` and the server-local content cache.
            - Selecting `HEAD` refuses the entire batch before any snapshot is deleted.
            - Removes each backup before its index record; missing backups still permit index cleanup, and partial failures remain retryable.
            - [Deletes immediately without extra confirmation](warning); there is no `--force` option.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (TTY and non-TTY default): per-snapshot deletion status, inline failure diagnostics, and summary on stdout.
            - [JSON](primary) (`--json`): JSON array of per-target objects (`target`, `target_type`, `status`, snapshot fields, and embedded `error`).
            "
        ),
    );
    help.finish()
}

#[derive(Debug, clap::Args)]
#[command(after_help = after_help())]
pub(super) struct DeleteArgs {
    #[command(flatten, next_help_heading = "Selection options")]
    selection: input::Multiple,
}
