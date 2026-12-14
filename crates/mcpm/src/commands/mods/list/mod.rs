//! Lists user-supplied mod paths using the shared CLI listing pipeline.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use kacco_rich::rich;
use tracing::debug;

use crate::{
    commands::{
        stdin,
        supports::mods::{
            list::{self, ListDisplayArgs, ListLoadingArgs},
            loaders::LoaderArgs,
        },
    },
    help::Help,
    output,
};

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Columns & Remote",
        &rich!(
            "
            - Default columns are `index`, `name`, `modid`, `version`, `filename`, and `loaders`; add `status` or select subsets with `-C`, `--columns`, or `--column`.
            - With `--ssh`, paths, cache reads, and source lookups run on the target host while the TUI stays local.
            "
        ),
    )
    .section("TUI Controls", &list::tui_controls_help())
    .section("Modes", &list::modes_help());
    help.finish()
}

#[derive(Args, Debug)]
#[command(defer(|command| {
    crate::help::Layout::new()
        .arg_headings(&[
            "Global options",
            crate::output::OUTPUT_OPTIONS_HEADING,
            "Loading options",
            "Filter",
            "Style options",
        ])
        .footer(after_help())
        .apply(command)
}))]
pub(super) struct ListArgs {
    /// Mod files or directories; append paths from stdin, one per line. Defaults to . when empty.
    #[arg(value_name = "PATH", num_args = 0..)]
    paths: Vec<PathBuf>,
    #[command(flatten)]
    display: ListDisplayArgs,
    #[command(flatten)]
    loading: ListLoadingArgs,
    #[command(flatten, next_help_heading = "Loading options")]
    cache: crate::commands::supports::mods::reuse::CacheArgs,
    #[command(flatten, next_help_heading = "Filter")]
    loaders: LoaderArgs,
}

#[tracing::instrument(level = "debug", skip_all, err(level = "debug"))]
pub(super) fn run(args: ListArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    let format = output::resolve("mods list", output::mods::list::MODE)?;
    let started = std::time::Instant::now();
    let _span = tracing::info_span!(
        "mod_list",
        source = if ssh.is_requested() { "ssh" } else { "local" }
    )
    .entered();
    tracing::info!("Starting mod list");
    debug!(loaders = ?args.loaders, loading = ?args.loading, display = ?args.display, "Selected mod list options");
    ssh.validate()?;
    let mut paths = stdin::append(args.paths)?;
    if paths.is_empty() {
        paths.push(PathBuf::from("."));
    }
    debug!(?paths, "Resolved mod list input paths");
    let result = list::run(
        kacco::operations::mods::list::Input {
            scope: kacco::operations::mods::loading::ScopeInput::Directory {
                directory: PathBuf::from("."),
                loaders: args.loaders.ids(),
                cache: args.cache.selection(),
            },
            selection: kacco::operations::mods::list::Selection::Paths(paths),
            parallelism: args.loading.parallelism(),
        },
        args.display,
        ssh,
        format,
    );
    tracing::debug!(
        success = result.is_ok(),
        elapsed_ms = started.elapsed().as_millis(),
        "Mod list ended"
    );
    result
}
