//! Removal of cache-owned names without changing exported files or external hard links.

use std::io::Write;

use anyhow::Result;
use clap::Args;
use kacco::operations::cache::{List, Remove, RemoveInput};
use kacco_rich::rich;

use super::input::Inputs;
use crate::{
    commands::CommandOutcome,
    help::{self, Help},
    output::{
        self, OutputFormat, ToConsole,
        cache::remove::{Output, Receipt},
    },
};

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
            - Pass `--yes` in non-interactive or machine output mode (`--json`); `--yes` [does not bypass stash protection](warning).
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
            - `{tools} cache remove --all --yes`
            - `{tools} cache remove --all --yes --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected default): prints each removed or missing object immediately.
            - [JSON](primary) (`--json`): JSON array of removal receipt objects on stdout.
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
            "Skip the `--all` confirmation; required for `--all` in non-interactive or machine output mode"
        ))
    )]
    yes: bool,
}

pub(super) async fn run(
    args: RemoveArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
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
                return Ok(CommandOutcome::Completed);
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
    let mut receipts = Vec::new();
    let mode = output::console_mode();
    while let Some(receipt) = stream.next().await {
        let receipt = receipt?;
        match context.format {
            OutputFormat::Json => receipts.push(receipt),
            OutputFormat::Console => {
                Receipt { receipt: &receipt }.to_console(out, mode)?;
                out.flush()?;
            }
            OutputFormat::Tsv | OutputFormat::Tui => {
                unreachable!("cache remove supports only Console and JSON")
            }
        }
    }
    if context.format == OutputFormat::Json {
        output::json::write_value(
            out,
            &Output {
                receipts: &receipts,
            },
        )?;
    }
    Ok(CommandOutcome::Completed)
}
