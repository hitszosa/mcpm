//! Checks server mod dependencies and duplicate top-level mods against registered server metadata.

use super::graph_input::ServerArgs;
use crate::{
    commands::{
        CommandOutcome,
        execution::Runtime,
        supports::mods::{
            dep_graph::check::{self, CheckOptions},
            reuse::QueryArgs,
        },
    },
    ssh::SshArgs,
};
use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

#[derive(Args, Debug)]
#[command(after_help = help())]
pub(super) struct CheckArgs {
    #[command(flatten)]
    server: ServerArgs,
    #[command(flatten)]
    cache: QueryArgs,
    #[command(flatten)]
    options: CheckOptions,
}

fn help() -> StyledStr {
    check::after_help(rich!(
        "Uses the registered server's loader, Minecraft version, and runtime components automatically. Supports remote servers via `--ssh` or a registered Remote workspace."
    ))
}

pub(super) fn run(args: CheckArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = check::resolve_format()?;
    Runtime::new()?.block_on(async move {
        let (executor, scope) = args.server.resolve(args.cache.no_cache, ssh).await?;
        check::run(scope, args.options, format, &executor).await
    })
}
