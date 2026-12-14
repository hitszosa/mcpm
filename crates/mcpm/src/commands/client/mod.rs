//! Client subcommand definitions and dispatch.

// Imports

use anyhow::Result;
use clap::{Args, Subcommand};
use kacco_rich::rich;

use crate::{commands::CommandOutcome, help::Help};

// Private Modules

mod check;
mod input;
mod launch;
mod list;
mod platform;
mod selector;

fn after_help() -> clap::builder::StyledStr {
    let client = &crate::program::roots().client;
    let mut help = Help::new();
    help.section(
        "Root Discovery",
        &rich!(
            "
            - Commands look for the nearest `.minecraft` ancestor directory and fall back to the current directory.
            - Pass an explicit path (or `--directory .`) to override automatic discovery.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            - `{client} list`
            - `{client} check 1.21.1`
            - `{client} launch 1.21.1 --username Steve`
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(crate) struct ClientArgs {
    #[command(subcommand)]
    command: ClientCommand,
}

#[derive(Subcommand, Debug)]
enum ClientCommand {
    /// Check local client libraries and assets; omit IDs to select interactively (Console, JSON).
    Check(check::CheckArgs),
    /// Launch local clients; omit IDs to select interactively (Console, JSON).
    Launch(Box<launch::LaunchArgs>),
    /// List normal and broken client profiles with loader versions (Console, TSV, JSON).
    List(list::ListArgs),
}

/// Executes the selected client subcommand and returns its full [`CommandOutcome`].
pub(crate) fn run(args: ClientArgs) -> Result<CommandOutcome> {
    match args.command {
        ClientCommand::Check(args) => check::run(args),
        ClientCommand::Launch(args) => launch::run(*args),
        ClientCommand::List(args) => list::run(args),
    }
}
