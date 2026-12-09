//! Commands for creating, registering, inspecting, and managing Velocity proxy nodes.

use anyhow::Result;
use clap::{Args, Subcommand};

mod attach;
mod config;
mod exec;
mod info;
mod init;
mod kill;
mod launch;
mod logs;
mod new;
mod reload;
mod status;
mod stop;
mod wait;

/// Command group for Velocity proxy node workspaces (`mcpm node` / `mcpm-tools node`).
#[derive(Args, Debug)]
#[command(defer(|cmd| crate::help::Layout::new().subcommands(HELP_GROUPS).apply(cmd)))]
pub(crate) struct NodeArgs {
    #[command(subcommand)]
    command: NodeCommand,
}

#[derive(Subcommand, Debug)]
enum NodeCommand {
    /// Create a Velocity proxy node in a new or empty directory (Console, JSON).
    New(new::NewArgs),
    /// Register a Local Velocity Node or a Remote workspace (Console, JSON).
    Init(Box<init::InitArgs>),
    /// Show Velocity node metadata, node.toml, and velocity.toml summary (Console, JSON).
    Info(info::InfoArgs),
    /// Inspect, edit, patch, validate, and introspect Velocity Node configuration files (Console, TSV, JSON).
    Config(config::NodeConfigArgs),
    /// Launch the Velocity node as an independent background process and attach by default (TUI, Console, JSON).
    Launch(launch::LaunchArgs),
    /// Attach to an existing Velocity node instance without starting it (TUI, Console, JSON).
    Attach(attach::AttachArgs),
    /// Show current Velocity node status and cluster topology; supports dynamic watch (TUI, Console, TSV, JSON).
    Status(status::StatusArgs),
    /// Reload Velocity configuration and reconcile direct cluster children (Console, JSON).
    Reload(reload::ReloadArgs),
    /// Inspect or follow managed Velocity node logs without sending commands (Console, JSON).
    Logs(logs::LogsArgs),
    /// Execute Velocity console commands without entering attach (Console, JSON).
    Exec(exec::ExecArgs),
    /// Gracefully shut down a running Velocity node or cancel a pending auto-restart (Console, JSON).
    Stop(stop::StopArgs),
    /// Force-kill a managed Velocity node process or cancel a pending auto-restart (Console, JSON).
    Kill(kill::KillArgs),
    /// Wait until a managed Velocity node reaches done or exited (Console, JSON).
    Wait(wait::WaitArgs),
}

/// Canonical categorized subcommand layout shared by `mcpm node`, `mcpm-server node`, and `mcpm-tools node`.
const HELP_GROUPS: crate::help::SubcommandGroups = &[
    ("Setup & Inspection", &["new", "init", "info"]),
    ("Configuration", &["config"]),
    (
        "Node Operations",
        &[
            "launch", "attach", "status", "reload", "logs", "exec", "stop", "kill", "wait",
        ],
    ),
    ("Other", &["help"]),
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
    command.mut_subcommand("launch", |launch| {
        launch::configure_shortcuts(launch, &globals)
    })
}

pub(crate) fn run(
    args: NodeArgs,
    ssh: crate::ssh::SshArgs,
) -> Result<crate::commands::CommandOutcome> {
    ssh.validate()?;
    match args.command {
        NodeCommand::New(args) => new::run(args, ssh),
        NodeCommand::Init(args) => init::run(*args, ssh),
        NodeCommand::Info(args) => info::run(args, ssh),
        NodeCommand::Config(args) => config::run(args, ssh),
        NodeCommand::Launch(args) => launch::run(args, ssh),
        NodeCommand::Attach(args) => attach::run(args, ssh),
        NodeCommand::Status(args) => status::run(args, ssh),
        NodeCommand::Reload(args) => reload::run(args, ssh),
        NodeCommand::Logs(args) => logs::run(args, ssh),
        NodeCommand::Exec(args) => exec::run(args, ssh),
        NodeCommand::Stop(args) => stop::run(args, ssh),
        NodeCommand::Kill(args) => kill::run(args, ssh),
        NodeCommand::Wait(args) => wait::run(args, ssh),
    }
}
