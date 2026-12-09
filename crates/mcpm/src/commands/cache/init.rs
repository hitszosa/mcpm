//! Explicit cache initialization on the selected execution host.

use std::io::Write;

use anyhow::Result;
use clap::Args;
use kacco::operations::cache::Init;
use kacco_rich::rich;

use crate::{
    commands::CommandOutcome,
    help::Help,
    output::{cache::init::Output, render_console_json},
};

fn after_help() -> clap::builder::StyledStr {
    let tools = &crate::program::roots().tools;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Initializes the selected cache directory (`~/.mcpm/cache/mods` by default, or `--directory PATH`) on the target host.
            - The directory must be missing or empty; fails if already populated.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{tools} cache init`
            - `{tools} cache --directory /srv/mcpm-cache init`
            - `{tools} cache init --json`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal and redirected default): prints the initialized directory path and storage version.
            - [JSON](primary) (`--json`): structured initialization object on stdout.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct InitArgs {}

pub(super) async fn run(
    _args: InitArgs,
    context: &super::Context,
    out: &mut impl Write,
) -> Result<CommandOutcome> {
    let result = context
        .executor()
        .await?
        .call::<Init>(context.cache.clone())
        .await?;
    render_console_json(out, &Output { init: &result }, context.format)?;
    Ok(CommandOutcome::Completed)
}
