//! Server-scoped deps using shared mod inspection and presentation.

use anyhow::Result;
use clap::Args;

use crate::{
    commands::supports::mods::{inspect, source_path::PathArgs},
    help::Help,
};
use mcpm_rich::rich;

use super::input::FileArgs;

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
            "Positional inputs match filename, exact modid, then exact display name in the server's mods directory (mods/ prefixes are accepted). Redirected stdin appends one query per nonblank line; [--input](important) controls stdin interpretation. Use [-a/--all](important) to inspect every archive. Passing no targets exits with an error."
        ),
    )
    .section(
        "Remote & Caching",
        &rich!(
            "Uses the server's declared loader and reads from the configured mod cache by default; pass [--no-cache](important) to parse archives directly. With [--ssh](important) or a registered Remote workspace, server paths, selections, and cache reads execute on the target host."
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
