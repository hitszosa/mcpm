//! Server-scoped info using shared mod inspection and presentation.

use anyhow::Result;
use clap::Args;

use crate::{
    commands::supports::mods::{inspect, reuse::QueryArgs},
    help::Help,
};
use mcpm_rich::rich;

use super::input::FileArgs;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "- [Console](important) (default in a terminal): formatted mod metadata, nested entries, and dependencies.\n- [Raw](important) ([--raw](important) or redirected stdout): NDJSON, one compact JSON object per selected file."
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
pub(super) struct InfoArgs {
    #[command(flatten)]
    files: FileArgs,
    #[command(flatten)]
    loading: inspect::LoadingArgs,
    #[command(flatten)]
    cache: QueryArgs,
}

pub(super) fn run(args: InfoArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    super::inspection::run(
        args.files,
        args.cache,
        args.loading.parallelism(),
        inspect::Display::Info,
        ssh,
    )
}
