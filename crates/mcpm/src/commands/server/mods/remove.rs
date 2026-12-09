//! Server-scoped `mods remove` (`rm`) command.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        execution::Runtime,
        supports::mods::{
            lifecycle::{self, remove::RemoveOptions},
            reuse::QueryArgs,
        },
    },
    ssh::SshArgs,
};

use super::{graph_input::resolve_server_scope, input::FileArgs};

#[derive(Args, Debug)]
#[command(after_help = help())]
pub(super) struct RemoveArgs {
    #[command(flatten)]
    files: FileArgs,
    #[command(flatten)]
    options: RemoveOptions,
    #[command(flatten)]
    cache: QueryArgs,
}

fn help() -> StyledStr {
    let server = &crate::program::roots().server;
    lifecycle::after_help_remove(
        rich!(
            "Operates on the registered server's `mods/` directory using its declared loader and Minecraft version. Supports `--ssh` and registered Remote workspaces."
        ),
        rich!(
            "- `{server} mods remove sodium`\n\
             - `{server} mods rm --file fabric-api.jar -n`\n\
             - `{server} mods remove -a -y`"
        ),
    )
}

pub(super) fn run(args: RemoveArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format =
        crate::output::resolve("mods remove", crate::output::server::mods::remove::MODE)?;
    let (server, selection) = args.files.read()?;
    Runtime::new()?.block_on(async move {
        let (executor, scope) = resolve_server_scope(server, args.cache.no_cache, ssh).await?;
        lifecycle::remove::run(scope, selection, args.options, format, &executor).await
    })
}
