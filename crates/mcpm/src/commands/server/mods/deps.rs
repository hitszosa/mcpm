//! Server-scoped deps using shared mod inspection and presentation.

use anyhow::Result;
use clap::Args;

use crate::{
    commands::supports::mods::{inspect, source_path::PathArgs},
    help::Help,
};
use kacco_rich::rich;

use super::input::FileArgs;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Selection",
        &rich!(
            "Positional inputs match filename, exact modid, then exact display name in the server's `mods/` directory (`mods/` prefixes are accepted). Redirected stdin appends one query per nonblank line (`--input` controls interpretation). Use `-a`/`--all` to inspect every archive; passing no targets exits with an error."
        ),
    )
    .section(
        "Remote & Caching",
        &rich!(
            "Uses the server's declared loader and reads from the configured mod cache by default; pass `--no-cache` to parse archives directly. With `--ssh` or a registered Remote workspace, server lookup, selections, and cache reads run on the target host."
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
    files: FileArgs,
    #[command(flatten)]
    loading: inspect::LoadingArgs,
    #[command(flatten)]
    cache: crate::commands::supports::mods::reuse::QueryArgs,
    #[command(flatten)]
    paths_output: PathArgs,
    /// Include the column header row in Raw TSV output; ignored by Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

pub(super) fn run(args: DepsArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    super::inspection::run(
        args.files,
        args.cache,
        args.loading.parallelism(),
        inspect::Display::Dependencies {
            paths: &args.paths_output,
            headers: args.headers,
        },
        ssh,
    )
}
