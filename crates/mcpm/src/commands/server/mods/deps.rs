//! Server-scoped deps using shared mod inspection and presentation.

use anyhow::Result;
use clap::Args;
use kacco_rich::rich;

use crate::{
    commands::supports::mods::{inspect, source_path::PathArgs},
    help::Help,
    output::{self, TsvArgs, server::mods::deps::Column as DepsColumn},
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
            - [Console](primary) (terminal default): grouped dependency declarations per mod.
            - [TSV](primary) (`--tsv` or redirected stdout): 9 default / 11 selectable columns (`path`, `source`, `loader`, `modid`, `version`, `dep_kind`, `dep_modid`, `version_req`, `side`, plus optional `ordering` and `reason`); `-H`/`--headers` prints column names and `--columns`/`--column` selects columns.
            - [JSON](primary) (`--json`): JSON array of dependency declaration objects (`path`, `filename`, `source`, `loader`, `modid`, `name`, `version`, `dep_kind`, `dep_modid`, `version_requirement`, `side`, `ordering`, `reason`).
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
    #[command(flatten)]
    tsv: TsvArgs<DepsColumn>,
}

pub(super) fn run(args: DepsArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    output::resolve("mods deps", output::server::mods::deps::MODE)?;
    super::inspection::run(
        args.files,
        args.cache,
        args.loading.parallelism(),
        inspect::Display::Dependencies {
            paths: &args.paths_output,
            tsv: &args.tsv,
        },
        ssh,
    )
}
