//! Commands for creating, registering, and managing Minecraft servers.

use anyhow::Result;
use clap::{Args, Subcommand};

mod add_loader;
mod attach;
mod config;
mod exec;
mod info;
mod init;
mod kill;
mod launch;
mod loader_spec;
mod logs;
mod mods;
mod new;
mod reload;
mod stash;
mod status;
mod stop;
mod wait;

#[derive(Args, Debug)]
#[command(defer(|cmd| crate::help::Layout::new().subcommands(HELP_GROUPS).apply(cmd)))]
pub(crate) struct ServerArgs {
    #[command(subcommand)]
    command: ServerCommand,
}

#[derive(Subcommand, Debug)]
enum ServerCommand {
    /// Create a vanilla, modded, or plugin-core server in a new or empty directory (Console, JSON).
    New(new::NewArgs),
    /// Register a Local Server or a Remote workspace (Console, JSON).
    Init(init::InitArgs),
    /// Install a mod loader onto a registered Vanilla server in place (Console, JSON).
    AddLoader(add_loader::AddLoaderArgs),
    /// Inspect, edit, patch, validate, and introspect Server or Node configuration files (Console, TSV, JSON).
    Config(config::ServerConfigArgs),
    /// Launch a Minecraft server or Velocity node and attach by default (TUI, Console, JSON).
    Launch(launch::LaunchArgs),
    /// Attach to an existing managed Minecraft server or Velocity node (TUI, Console, JSON).
    Attach(attach::AttachArgs),
    /// Inspect or follow managed server or Velocity node logs without sending commands (Console, JSON).
    Logs(logs::LogsArgs),
    /// Execute console commands on a running Minecraft server or Velocity node (Console, JSON).
    Exec(exec::ExecArgs),
    /// Gracefully stop a running server or Velocity node, or cancel a pending auto-restart (Console, JSON).
    Stop(stop::StopArgs),
    /// Force-kill a managed server or Velocity node, or cancel a pending auto-restart (Console, JSON).
    Kill(kill::KillArgs),
    /// Wait until a managed server or Velocity node reaches a target state (Console, JSON).
    Wait(wait::WaitArgs),
    /// Show server or Velocity node metadata and configuration (Console, JSON).
    Info(info::InfoArgs),
    /// Show current server or Velocity node status and cluster topology; supports dynamic watch on Velocity (TUI, Console, TSV, JSON).
    Status(status::StatusArgs),
    /// Reload a Velocity node and reconcile its direct cluster children (Console, JSON).
    Reload(reload::ReloadArgs),
    /// Create, inspect, and manage Velocity proxy nodes.
    Node(crate::commands::node::NodeArgs),
    /// Inspect, install, and manage mods for a registered server.
    Mods(mods::ModsArgs),
    /// Save, inspect and switch complete Mod snapshots.
    Stash(stash::StashArgs),
    /// Inspect Minecraft crash report files (Console, TSV, JSON).
    CrashReport(crate::commands::crash_report::CrashReportArgs),
    /// Inspect command help and terminal presentation.
    Debug(crate::commands::debug::DebugArgs),
}

/// Canonical categorized subcommand layout shared by `mcpm`, `mcpm-server`, and `mcpm-tools server`.
const HELP_GROUPS: crate::help::SubcommandGroups = &[
    ("Setup & Inspection", &["new", "init", "info"]),
    ("Configuration", &["config", "add-loader"]),
    (
        "Server & Node Operations",
        &[
            "launch", "attach", "status", "reload", "logs", "exec", "stop", "kill", "wait",
        ],
    ),
    ("Proxy Nodes", &["node"]),
    ("Mod Management", &["mods", "stash"]),
    ("Other", &["crash-report", "debug", "help"]),
];

/// Registers dynamic `launch` shortcut flags that depend on inherited global options.
pub(crate) fn configure(command: clap::Command, inherited: &[clap::Arg]) -> clap::Command {
    let mut globals = inherited.to_vec();
    globals.extend(
        command
            .get_arguments()
            .filter(|arg| arg.is_global_set())
            .cloned(),
    );
    command
        .mut_subcommand("launch", |launch| {
            launch::configure_shortcuts(launch, &globals)
        })
        .mut_subcommand("node", |node| {
            crate::commands::node::configure(node, &globals)
        })
}

pub(crate) fn run(
    args: ServerArgs,
    ssh: crate::ssh::SshArgs,
    program: crate::program::Program,
) -> Result<crate::commands::CommandOutcome> {
    ssh.validate()?;
    let result = match args.command {
        ServerCommand::Debug(args) => {
            anyhow::ensure!(
                !ssh.is_requested() || args.supports_ssh(),
                "this debug command runs locally and does not accept --ssh"
            );
            return crate::commands::debug::run(args, ssh, program);
        }
        ServerCommand::Launch(args) => return launch::run(args, ssh),
        ServerCommand::Attach(args) => return attach::run(args, ssh),
        ServerCommand::Logs(args) => return logs::run(args, ssh),
        ServerCommand::Exec(args) => return exec::run(args, ssh),
        ServerCommand::Stop(args) => return stop::run(args, ssh),
        ServerCommand::Kill(args) => return kill::run(args, ssh),
        ServerCommand::Wait(args) => return wait::run(args, ssh),
        ServerCommand::New(args) => return new::run(args, ssh),
        ServerCommand::Init(args) => return init::run(args, ssh),
        ServerCommand::AddLoader(args) => return add_loader::run(args, ssh),
        ServerCommand::Config(args) => return config::run(args, ssh),
        ServerCommand::Info(args) => return info::run(args, ssh),
        ServerCommand::Status(args) => return status::run(args, ssh),
        ServerCommand::Reload(args) => return reload::run(args, ssh),
        ServerCommand::Node(args) => return crate::commands::node::run(args, ssh),
        ServerCommand::Mods(args) => return mods::run(args, ssh),
        ServerCommand::Stash(args) => return stash::run(args, ssh),
        ServerCommand::CrashReport(args) => crate::commands::crash_report::run(args, ssh),
    };
    result.map(|()| crate::commands::CommandOutcome::Completed)
}
