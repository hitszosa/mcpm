//! Resolves ordered server mod queries for the shared CLI listing pipeline.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;
use kacco_rich::rich;

use crate::{
    commands::supports::mods::{
        list::{self, ListDisplayArgs, ListLoadingArgs},
        reuse::QueryArgs,
        selection::SelectionArgs,
    },
    help::{self, Help},
    output,
    ssh::SshArgs,
};

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Selection & Remote",
        &rich!(
            "
            - With no inputs, lists every mod in the server's `mods/` directory. Positional inputs and redirected stdin lines match filename, exact modid, then exact display name (`mods/` prefixes are accepted).
            - Default columns are `index`, `name`, `modid`, `version`, `filename`, and `loaders`; add `status` or select subsets with `-C`, `--columns`, or `--column`.
            - With `--ssh` or a registered Remote workspace, server lookup, selections, cache reads, and source requests run on the target host while the TUI stays local.
            "
        ),
    )
    .section("TUI Controls", &list::tui_controls_help())
    .section("Modes", &list::modes_help());
    help.finish()
}

#[derive(Args, Debug)]
#[command(defer(|command| {
    let command = command.mut_args(|arg| {
        if matches!(arg.get_id().as_str(), "file" | "modid" | "name" | "all") {
            arg.help_heading("Input options")
        } else {
            arg
        }
    });
    help::Layout::new()
        .arg_headings(&[
            "Global options",
            crate::output::OUTPUT_OPTIONS_HEADING,
            "Loading options",
            "Input options",
            "Filter",
            "Style options",
        ])
        .footer(after_help())
        .apply(command)
}))]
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
    #[command(flatten)]
    selection: SelectionArgs,
    #[command(flatten)]
    display: ListDisplayArgs,
    #[command(flatten)]
    loading: ListLoadingArgs,
    #[command(flatten, next_help_heading = "Loading options")]
    cache: QueryArgs,
}

pub(super) fn run(args: ListArgs, ssh: SshArgs) -> Result<()> {
    let format = output::resolve("mods list", output::server::mods::list::MODE)?;
    let selection = args.selection.with_stdin()?.into_selection();
    list::run(
        kacco::operations::mods::list::Input {
            scope: kacco::operations::mods::loading::ScopeInput::Server {
                path: args.path,
                no_cache: args.cache.no_cache,
            },
            selection: kacco::operations::mods::list::Selection::Queries(
                kacco::operations::mods::loading::selection::SelectionInput::from_selection(
                    selection,
                )?,
            ),
            parallelism: args.loading.parallelism(),
        },
        args.display,
        ssh,
        format,
    )
}
