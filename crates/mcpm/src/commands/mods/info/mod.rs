//! Resolves user-selected mod files for shared info inspection.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use kacco_rich::rich;

use crate::{
    commands::supports::mods::{inspect, loaders::LoaderArgs},
    help::Help,
    output,
};

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "Positional inputs match filename, exact modid, then exact display name in `-d`/`--directory`. Redirected stdin appends one query per nonblank line (`--input` controls interpretation). Use `-a`/`--all` to inspect every archive; passing no targets exits with an error."
        ),
    )
    .section(
        "Remote & Caching",
        &rich!(
            "Reads from the default mod cache when available; pass `--no-cache` to parse archives directly or `--cache-dir` to select an initialized cache. With `--ssh`, directory lookups, file reads, and cache access run on the target host."
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default for both terminal and piped output): formatted mod metadata, nested entries, failed loaders, and dependencies (plain indented text without ANSI colors when piped).
            - [JSON](primary) (`--json`): JSON array of full per-file inspection objects including nested declarations, dependencies, and failed loaders.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct InfoArgs {
    #[command(flatten)]
    items: crate::commands::supports::mods::selection::ItemArgs,
    /// Directory searched by modid/name and --all; relative filenames use this directory.
    #[arg(short = 'd', long, value_name = "PATH", default_value = ".")]
    directory: PathBuf,
    #[command(flatten)]
    loaders: LoaderArgs,
    #[command(flatten)]
    loading: inspect::LoadingArgs,
    #[command(flatten)]
    cache: crate::commands::supports::mods::reuse::CacheArgs,
}

pub(super) fn run(args: InfoArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    output::resolve("mods info", output::mods::info::MODE)?;
    let selection = args.items.read()?;
    super::inspection::run(
        selection,
        args.directory,
        args.loaders,
        args.cache.selection(),
        args.loading.parallelism(),
        inspect::Display::Info,
        ssh,
    )
}
