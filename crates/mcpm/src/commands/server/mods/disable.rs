//! Server-scoped `mods disable` command.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        execution::Runtime,
        supports::mods::{
            lifecycle::{self, set_enabled::SetEnabledOptions},
            reuse::QueryArgs,
        },
    },
    ssh::SshArgs,
};

use super::{graph_input::resolve_server_scope, input::FileArgs};

#[derive(Args, Debug)]
#[command(after_help = help())]
pub(super) struct DisableArgs {
    #[command(flatten)]
    files: FileArgs,
    #[command(flatten)]
    options: SetEnabledOptions,
    #[command(flatten)]
    cache: QueryArgs,
}

fn help() -> StyledStr {
    let server = &crate::program::roots().server;
    lifecycle::after_help_set_enabled(
        false,
        rich!(
            "Operates on the registered server's `mods/` directory using its declared loader and Minecraft version. Supports `--ssh` and registered Remote workspaces."
        ),
        rich!(
            "- `{server} mods disable sodium`\n\
             - `{server} mods disable --modid iris -n`\n\
             - `printf '%s\\n' sodium iris | {server} mods disable --input modid -f`"
        ),
    )
}

pub(super) fn run(args: DisableArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format =
        crate::output::resolve("mods disable", crate::output::server::mods::disable::MODE)?;
    let (server, selection) = args.files.read()?;
    Runtime::new()?.block_on(async move {
        let (executor, scope) = resolve_server_scope(server, args.cache.no_cache, ssh).await?;
        lifecycle::set_enabled::run(scope, selection, false, args.options, format, &executor).await
    })
}
