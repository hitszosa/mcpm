//! Checks mod dependencies and duplicate top-level mods in a standalone mod directory.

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
            dep_graph::check::{self, CheckOptions},
            loaders::LoaderArgs,
            reuse::CacheArgs,
            target,
        },
    },
    ssh::SshArgs,
};

#[derive(Args, Debug)]
#[command(after_help = help())]
pub(super) struct CheckArgs {
    /// Directory containing mod files; defaults to the current directory.
    #[arg(value_name = "DIR", default_value = ".")]
    directory: PathBuf,
    #[command(flatten)]
    loaders: LoaderArgs,
    #[command(flatten)]
    cache: CacheArgs,
    #[command(flatten)]
    options: CheckOptions,
}

fn help() -> StyledStr {
    check::after_help(rich!(
        "Scans enabled `.jar` files in the target directory (not recursive). Use `--loader` or `--loaders` to restrict loaders, and `--external` to supply runtime components such as `fabric:minecraft:1.21.1`. Supports remote directories via `--ssh`."
    ))
}

pub(super) fn run(args: CheckArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = check::resolve_format()?;
    Runtime::new()?.block_on(async move {
        let mut scope = ScopeInput::Directory {
            directory: args.directory,
            loaders: args.loaders.ids(),
            cache: args.cache.selection(),
        };
        let executor = target::executor(&mut scope, ssh).await?;
        check::run(scope, args.options, format, &executor).await
    })
}
