//! Server-scoped info using shared mod inspection and presentation.

use anyhow::Result;
use clap::Args;
use kacco_rich::rich;

use crate::{
    commands::supports::mods::{inspect, reuse::QueryArgs},
    help::Help,
    output,
};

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
    files: FileArgs,
    #[command(flatten)]
    loading: inspect::LoadingArgs,
    #[command(flatten)]
    cache: QueryArgs,
}

pub(super) fn run(args: InfoArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    output::resolve("mods info", output::server::mods::info::MODE)?;
    super::inspection::run(
        args.files,
        args.cache,
        args.loading.parallelism(),
        inspect::Display::Info,
        ssh,
    )
}
