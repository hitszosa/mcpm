//! Server-scoped `mods enable` command.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use mcpm_rich::rich;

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
pub(super) struct EnableArgs {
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
        true,
        rich!(
            "Operates on the registered server's `mods/` directory using its declared loader and Minecraft version. Supports remote servers via [--ssh](important) or a registered Remote workspace."
        ),
        rich!(
            "- `{server} mods enable sodium`\n\
             - `{server} mods enable --file sodium-fabric.jar.disabled -n`\n\
             - `{server} mods enable -a -f`"
        ),
    )
}

pub(super) fn run(args: EnableArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let (server, selection) = args.files.read()?;
    Runtime::new()?.block_on(async move {
        let (executor, scope) = resolve_server_scope(server, args.cache.no_cache, ssh).await?;
        lifecycle::set_enabled::run(scope, selection, true, args.options, &executor).await
    })
}
