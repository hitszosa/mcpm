//! Removal of cache-owned names without changing exported files or external hard links.

use anyhow::Result;
use clap::Args;
use mcpm_backend::operations::cache::{List, Remove, RemoveInput};
use mcpm_rich::rich;
use std::io::Write;

use super::input::Inputs;
use crate::help::{self, Help};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "
            - `HASH` arguments and redirected stdin are combined (one complete BLAKE3 per nonblank line).
            - `--all` removes the complete inventory, including orphan metadata; conflicts with `HASH` arguments and nonblank stdin.
            "
        ),
    );
    help.section(
        "Confirmation & Safety",
        &rich!(
            "
            - Before removing all entries, the selected host and resolved cache path are shown for confirmation (default [No](primary)); only keys listed before confirmation are removed.
            - Pass `--yes` in Raw or non-interactive mode; `--yes` [does not bypass stash protection](warning).
            - Exported copies and hard links remain unaffected; the first failure stops processing while completed removals remain.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache remove HASH`
            - `{tools} cache remove --all`
            - `{tools} --raw cache remove --all --yes`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default) and [Raw](primary) (TSV; `--raw` or redirected stdout; `--headers` adds a Raw header).
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct RemoveArgs {
    #[command(flatten)]
    inputs: Inputs,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Skip the `--all` confirmation; required for `--all` in Raw or non-interactive mode"
        ))
    )]
    yes: bool,
}

pub(super) async fn run(
    args: RemoveArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<()> {
    let inputs = args.inputs.read()?;
    let executor = context.executor().await?;
    let mut directory = None;
    let ids = match inputs {
        super::input::Selection::Ids(ids) => ids,
        super::input::Selection::All => {
            let inventory = executor.call::<List>(context.cache.clone()).await?;
            if !crate::commands::confirm::cache_removal(
                &inventory.directory,
                &context.target,
                args.yes,
            )? {
                return Ok(());
            }
            directory = Some(inventory.directory);
            inventory
                .entries
                .into_iter()
                .map(|entry| entry.key)
                .collect()
        }
    };
    let mut stream = executor
        .call::<Remove>(RemoveInput {
            cache: context.cache.clone(),
            directory,
            ids,
        })
        .await?;
    let mut first = true;
    while let Some(receipt) = stream.next().await {
        let receipt = receipt?;
        crate::display::cache::operations::removed(
            out,
            receipt.id,
            receipt.removed,
            context.headers && first,
        )?;
        out.flush()?;
        first = false;
    }
    Ok(())
}
