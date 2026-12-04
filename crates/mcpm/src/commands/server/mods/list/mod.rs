//! Resolves ordered server mod queries for the shared CLI listing pipeline.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

use crate::{
    commands::supports::mods::{
        list::{self, ListDisplayArgs, ListLoadingArgs},
        reuse::QueryArgs,
        selection::SelectionArgs,
    },
    help::{self, Help},
    ssh::SshArgs,
};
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
        "Selection & Remote",
        &rich!(
            "With no inputs, lists every mod in the server's mods directory. Positional inputs and redirected stdin lines match filename, exact modid, then exact display name (mods/ prefixes are accepted). Default columns are [index](important), [name](important), [modid](important), [version](important), [filename](important), and [loaders](important); add [status](important) via [-C](important), [--columns](important), or [--column](important). With [--ssh](important) or a registered Remote workspace, server paths, selections, cache reads, and source requests execute on the target host."
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(
    defer(|command| help::grouped(command, &[
        "Global options", "Mode options", "Loading options", "Input options", "Filter", "Style options",
        "Console-only options",
    ])),
    after_help = after_help()
)]
pub(super) struct ListArgs {
    /// Registered server directory; defaults to the current directory.
    #[arg(
        short = 's',
        long = "server",
        value_name = "PATH",
        default_value = ".",
        help_heading = "Input options"
    )]
    path: PathBuf,
    #[command(flatten, next_help_heading = "Input options")]
    selection: SelectionArgs,
    #[command(flatten)]
    display: ListDisplayArgs,
    #[command(flatten)]
    loading: ListLoadingArgs,
    #[command(flatten)]
    cache: QueryArgs,
}

pub(super) fn run(args: ListArgs, ssh: SshArgs) -> Result<()> {
    let selection = args.selection.with_stdin()?.into_selection();
    list::run(
        mcpm_backend::operations::mods::list::Input {
            scope: mcpm_backend::operations::mods::loading::ScopeInput::Server {
                path: args.path,
                no_cache: args.cache.no_cache,
            },
            selection: mcpm_backend::operations::mods::list::Selection::Queries(
                mcpm_backend::operations::mods::loading::selection::SelectionInput::from_selection(
                    selection,
                )?,
            ),
            parallelism: args.loading.parallelism(),
        },
        args.display,
        ssh,
    )
}
