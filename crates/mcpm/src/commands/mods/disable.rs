//! Standalone `mcpm-tools mods disable` command.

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
            lifecycle::{self, set_enabled::SetEnabledOptions},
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
pub(super) struct DisableArgs {
    #[command(flatten)]
    items: ItemArgs,
    /// Directory containing mod files; defaults to the current directory.
    #[arg(short = 'd', long, value_name = "PATH", default_value = ".")]
    directory: PathBuf,
    #[command(flatten)]
    loaders: LoaderArgs,
    #[command(flatten)]
    options: SetEnabledOptions,
    #[command(flatten)]
    cache: CacheArgs,
}

fn help() -> StyledStr {
    let tools = &crate::program::roots().tools;
    lifecycle::after_help_set_enabled(
        false,
        rich!(
            "Operates on `-d`/`--directory` (defaults to `.`). Use `-l`/`--loader` or `-L`/`--loaders` to restrict loaders, and `--ssh` to manage remote directories."
        ),
        rich!(
            "- `{tools} mods disable sodium -d ./mods`\n\
             - `{tools} mods disable --modid iris -d ./mods -n`\n\
             - `printf '%s\\n' sodium iris | {tools} mods disable -d ./mods --input modid -f`"
        ),
    )
}

pub(super) fn run(args: DisableArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = crate::output::resolve("mods disable", crate::output::mods::disable::MODE)?;
    let selection = args.items.read()?;
    Runtime::new()?.block_on(async move {
        let mut scope = ScopeInput::Directory {
            directory: args.directory,
            loaders: args.loaders.ids(),
            cache: args.cache.selection(),
        };
        let executor = target::executor(&mut scope, ssh).await?;
        lifecycle::set_enabled::run(scope, selection, false, args.options, format, &executor).await
    })
}
