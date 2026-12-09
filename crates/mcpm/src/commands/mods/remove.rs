//! Standalone `mcpm-tools mods remove` (`rm`) command.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco::operations::mods::loading::ScopeInput;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        execution::Runtime,
        supports::mods::{
            lifecycle::{self, remove::RemoveOptions},
            loaders::LoaderArgs,
            reuse::CacheArgs,
            selection::ItemArgs,
            target,
        },
    },
    ssh::SshArgs,
};

#[derive(Args, Debug)]
#[command(after_help = help())]
pub(super) struct RemoveArgs {
    #[command(flatten)]
    items: ItemArgs,
    /// Directory containing mod files; defaults to the current directory.
    #[arg(short = 'd', long, value_name = "PATH", default_value = ".")]
    directory: PathBuf,
    #[command(flatten)]
    loaders: LoaderArgs,
    #[command(flatten)]
    options: RemoveOptions,
    #[command(flatten)]
    cache: CacheArgs,
}

fn help() -> StyledStr {
    let tools = &crate::program::roots().tools;
    lifecycle::after_help_remove(
        rich!(
            "Operates on `-d`/`--directory` (defaults to `.`). Use `-l`/`--loader` or `-L`/`--loaders` to restrict loaders, and `--ssh` to manage remote directories."
        ),
        rich!(
            "- `{tools} mods remove sodium -d ./mods`\n\
             - `{tools} mods rm --file fabric-api.jar -d ./mods -n`\n\
             - `{tools} mods remove -a -d ./mods -y`"
        ),
    )
}

pub(super) fn run(args: RemoveArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = crate::output::resolve("mods remove", crate::output::mods::remove::MODE)?;
    let selection = args.items.read()?;
    Runtime::new()?.block_on(async move {
        let mut scope = ScopeInput::Directory {
            directory: args.directory,
            loaders: args.loaders.ids(),
            cache: args.cache.selection(),
        };
        let executor = target::executor(&mut scope, ssh).await?;
        lifecycle::remove::run(scope, selection, args.options, format, &executor).await
    })
}
