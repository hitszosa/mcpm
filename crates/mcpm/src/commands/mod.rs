//! CLI command dispatch and shared presentation support.

pub(crate) mod cache;
mod cache_support;
pub(crate) mod client;
mod confirm;
pub(crate) mod crash_report;
pub(crate) mod customize;
pub(crate) mod debug;
mod execution;
pub(crate) mod mods;
pub(crate) mod node;
pub(crate) mod server;
mod source_support;
mod stdin;
pub(crate) mod supports;
mod terminal_input;

use anyhow::Result;

use clap::Subcommand;

use self::{
    client::ClientArgs, crash_report::CrashReportArgs, debug::DebugArgs, mods::ModsArgs,
    node::NodeArgs, server::ServerArgs,
};

#[derive(Subcommand, Debug)]
pub(crate) enum Command {
    /// Manage explicitly stored cache objects.
    Cache(crate::commands::cache::CacheArgs),
    /// Inspect Minecraft crash report files (Console, TSV, JSON).
    CrashReport(CrashReportArgs),
    /// Customize terminal themes and loader colors (TUI, Console, TSV, JSON).
    Customize(crate::commands::customize::CustomizeArgs),
    /// Inspect mcpm's terminal presentation and diagnostics.
    Debug(DebugArgs),
    /// Inspect and launch local Minecraft clients.
    Client(ClientArgs),
    /// Create, inspect, and manage Velocity proxy nodes.
    Node(NodeArgs),
    /// Inspect local Minecraft servers.
    Server(ServerArgs),
    /// Inspect local mod files and search remote sources.
    Mods(ModsArgs),
}

/// A child process status remains a successful command operation with its own exit code.
pub(crate) enum CommandOutcome {
    Completed,
    Exited(u32),
}

pub(crate) fn run(
    command: Command,
    ssh: crate::ssh::SshArgs,
    program: crate::program::Program,
) -> Result<CommandOutcome> {
    ssh.validate()?;
    let supports_ssh = match &command {
        Command::Mods(_)
        | Command::Node(_)
        | Command::Server(_)
        | Command::Cache(_)
        | Command::CrashReport(_) => true,
        Command::Debug(args) => args.supports_ssh(),
        Command::Customize(_) | Command::Client(_) => false,
    };
    if ssh.is_requested() && !supports_ssh {
        anyhow::bail!(
            "--ssh and --ssh-daemon are supported by {} cache/mods/node/crash-report/debug lock and {} init/info/node/stash/mods/crash-report",
            crate::program::roots().tools,
            crate::program::roots().server
        );
    }
    let result = match command {
        Command::Customize(args) => customize::run(args),
        Command::CrashReport(args) => crash_report::run(args, ssh),
        Command::Debug(args) => return debug::run(args, ssh, program),
        Command::Mods(args) => return mods::run(args, ssh),
        Command::Client(args) => return client::run(args),
        Command::Cache(args) => return cache::run(args, ssh),
        Command::Node(args) => return node::run(args, ssh),
        Command::Server(args) => return server::run(args, ssh, program),
    };
    result.map(|()| CommandOutcome::Completed)
}
