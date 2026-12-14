//! Explicit rebuilding of the generic derived content lookup index.

use std::io::Write;

use anyhow::Result;
use clap::Args;
use kacco::operations::cache::RebuildIndex;
use kacco_rich::rich;

use crate::{
    commands::CommandOutcome,
    help::Help,
    output::{cache::rebuild_index::Output, render_console_json},
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Scans cached content and rebuilds the derived imohash lookup index on the selected host.
            - Refused on server stash caches unless `--no-protect-stash` is passed.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache rebuild-index`
            - `{tools} cache rebuild-index --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected default): prints the rebuilt object count.
            - [JSON](primary) (`--json`): structured rebuild summary object on stdout.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct RebuildIndexArgs {}

pub(super) async fn run(
    _args: RebuildIndexArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let indexed = context
        .executor()
        .await?
        .call::<RebuildIndex>(context.cache.clone())
        .await?;
    render_console_json(out, &Output { indexed }, context.format)?;
    Ok(CommandOutcome::Completed)
}
