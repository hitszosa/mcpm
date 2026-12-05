//! Resolves user-selected mod files for shared deps inspection.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

use crate::{
    commands::supports::mods::{inspect, loaders::LoaderArgs, source_path::PathArgs},
    help::Help,
};
use kacco_rich::rich;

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
            - [Console](primary) (terminal default): grouped dependency declarations per mod.
            - [Raw](primary) (`--raw` or redirected stdout): 9-column TSV (`path`, `source`, `loader`, `modid`, `version`, `dep_kind`, `dep_modid`, `version_req`, `side`); `-H`/`--headers` prints column names.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct DepsArgs {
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
    #[command(flatten)]
    paths_output: PathArgs,
    /// Include the column header row in Raw TSV output; ignored by Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

pub(super) fn run(args: DepsArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    let selection = args.items.read()?;
    super::inspection::run(
        selection,
        args.directory,
        args.loaders,
        args.cache.selection(),
        args.loading.parallelism(),
        inspect::Display::Dependencies {
            paths: &args.paths_output,
            headers: args.headers,
        },
        ssh,
    )
}
