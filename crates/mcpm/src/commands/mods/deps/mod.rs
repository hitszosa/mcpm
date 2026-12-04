//! Resolves user-selected mod files for shared deps inspection.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

use crate::{
    commands::supports::mods::{inspect, loaders::LoaderArgs, source_path::PathArgs},
    help::Help,
};
use mcpm_rich::rich;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "- [Console](important) (default in a terminal): grouped dependency declarations per mod.\n- [Raw](important) ([--raw](important) or redirected stdout): 9-column TSV ([path](important), [source](important), [loader](important), [modid](important), [version](important), [dep_kind](important), [dep_modid](important), [version_req](important), [side](important)). [-H/--headers](important) prints the header row."
        ),
    )
    .section(
        "Selection",
        &rich!(
            "Positional inputs match filename, exact modid, then exact display name in [-d/--directory](important). Redirected stdin appends one query per nonblank line; [--input](important) controls stdin interpretation. Use [-a/--all](important) to inspect every archive. Passing no targets exits with an error."
        ),
    )
    .section(
        "Remote & Caching",
        &rich!(
            "Reads from the default mod cache when available; pass [--no-cache](important) to parse archives directly or [--cache-dir](important) to select an initialized cache. With [--ssh](important), directory lookups, file reads, and cache access execute on the target host."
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
