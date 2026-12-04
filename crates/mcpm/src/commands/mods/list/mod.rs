//! Lists user-supplied mod paths using the shared CLI listing pipeline.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use tracing::debug;

use crate::commands::stdin;

use crate::commands::supports::mods::{
    list::{self, ListDisplayArgs, ListLoadingArgs},
    loaders::LoaderArgs,
};
use crate::help::Help;
use mcpm_rich::rich;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "- [TUI](important) (default in a terminal): browse, filter, and inspect mods; identifies outer JARs on configured sources (override with [--source](important)/[--sources](important); default parallelism: 10).\n- [Console](important) ([-N/--no-ui](important)): prints a formatted list; ignores [--source](important)/[--sources](important).\n- [Raw](important) ([--raw](important) or redirected stdout): pure TSV output without tree indentation or loader brackets; [-H/--headers](important) prints the header row."
        ),
    )
    .section(
        "Columns & Remote",
        &rich!(
            "Default columns are [index](important), [name](important), [modid](important), [version](important), [filename](important), and [loaders](important); select [status](important) or custom subsets with [-C](important), [--columns](important), or [--column](important). With [--ssh](important), paths, cache reads, and source lookups run on the target host."
        ),
    )
    .section(
        "TUI Keys",
        &rich!(
            "Up/Down, PageUp/PageDown, Home/End navigate; F opens Filter (@name, @modid, @version, @file, @status, @loaders; Esc/Q closes); Left/Right or Space expands/collapses one level; e expands all; Tab switches cards; c copies the selected Details field; Enter opens files for a matched source Details field or toggles full details; i shows skipped files; q/Esc quits."
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(
    defer(|command| crate::help::grouped(command, &[
        "Global options",
        "Mode options", "Loading options",
        "Filter",
        "Style options",
        "Console-only options",
    ])),
    after_help = after_help()
)]
pub(super) struct ListArgs {
    /// Mod files or directories; append paths from stdin, one per line. Defaults to . when empty.
    #[arg(value_name = "PATH", num_args = 0..)]
    paths: Vec<PathBuf>,
    #[command(flatten)]
    display: ListDisplayArgs,
    #[command(flatten)]
    loading: ListLoadingArgs,
    #[command(flatten)]
    cache: crate::commands::supports::mods::reuse::CacheArgs,
    #[command(flatten, next_help_heading = "Filter")]
    loaders: LoaderArgs,
}

#[tracing::instrument(level = "debug", skip_all, err(level = "debug"))]
pub(super) fn run(args: ListArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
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
        mcpm_backend::operations::mods::list::Input {
            scope: mcpm_backend::operations::mods::loading::ScopeInput::Directory {
                directory: PathBuf::from("."),
                loaders: args.loaders.ids(),
                cache: args.cache.selection(),
            },
            selection: mcpm_backend::operations::mods::list::Selection::Paths(paths),
            parallelism: args.loading.parallelism(),
        },
        args.display,
        ssh,
    );
    tracing::debug!(
        success = result.is_ok(),
        elapsed_ms = started.elapsed().as_millis(),
        "Mod list ended"
    );
    result
}
