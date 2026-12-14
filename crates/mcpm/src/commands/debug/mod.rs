//! Debug command arguments and dispatch, isolated from operational commands.

use anyhow::Result;
use clap::{Args, Subcommand};
use kacco_rich::rich;

use crate::help::Help;

mod all_help;
mod hello;
mod lock;
mod palette;
mod validate;

fn after_help() -> clap::builder::StyledStr {
    let mut help = Help::new();
    help.section(
        "Remote Support",
        &rich!(
            "
            - `debug lock` supports `--ssh` to acquire locks on a remote host.
            - All other `debug` subcommands run locally and reject `--ssh`.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(crate) struct DebugArgs {
    #[command(subcommand)]
    command: DebugCommand,
}

impl DebugArgs {
    pub(crate) fn supports_ssh(&self) -> bool {
        matches!(self.command, DebugCommand::Lock(_))
    }
}

#[derive(Subcommand, Debug)]
enum DebugCommand {
    /// Show the installed version and a quick start for managing Minecraft servers (Console, JSON).
    Hello,
    /// Preview the 16 terminal colors, default foreground, and active theme roles (TUI, Console, JSON).
    Palette(palette::PaletteArgs),
    /// Print long help for the root, every command group, and every command (Console, JSON).
    AllHelp,
    /// Acquire and hold mcpm locks for concurrency debugging (Console, JSON).
    Lock(lock::LockArgs),
    /// Verify the running installation and SHA-256 of all files listed in its release manifest (Console, TSV, JSON).
    Validate(validate::ValidateArgs),
}

pub(crate) fn run(
    args: DebugArgs,
    ssh: crate::ssh::SshArgs,
    program: crate::program::Program,
) -> Result<crate::commands::CommandOutcome> {
    let result = match args.command {
        DebugCommand::Hello => hello::run(),
        DebugCommand::Palette(args) => palette::run(args),
        DebugCommand::AllHelp => all_help::run(program),
        DebugCommand::Lock(args) => lock::run(args, ssh),
        DebugCommand::Validate(args) => return validate::run(args),
    };
    result.map(|()| crate::commands::CommandOutcome::Completed)
}
