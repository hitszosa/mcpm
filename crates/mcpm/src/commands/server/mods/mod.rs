//! Server-scoped mod commands that resolve inputs through registered server metadata.

use anyhow::Result;
use clap::{Args, Subcommand};

mod cache;
mod check;
mod dep_graph;
mod deps;
mod digest;
mod graph_input;
mod info;
mod input;
mod inspection;
mod install;
mod list;
mod source;

#[derive(Args, Debug)]
pub(super) struct ModsArgs {
    #[command(subcommand)]
    command: ModsCommand,
}

#[derive(Subcommand, Debug)]
enum ModsCommand {
    /// Build and view dependency graphs for a registered server.
    DepGraph(dep_graph::DepGraphArgs),
    /// Check server mod dependencies and report problems (Console, Raw).
    Check(check::CheckArgs),
    /// Browse and list server mods using the declared loader (TUI, Console, Raw).
    List(list::ListArgs),
    /// Cache server mod archives and metadata using the declared loader (Console, Raw).
    Cache(cache::CacheArgs),
    /// Show metadata and dependencies of server mod files (Console, Raw).
    Info(info::InfoArgs),
    /// Show direct dependency declarations from server mod files (Console, Raw).
    Deps(deps::DepsArgs),
    /// Compute file size and digests for selected server mod archives (Console, Raw).
    Digest(digest::DigestArgs),
    /// Install remote mods directly into the server's mods directory (Console, Raw).
    Install(install::InstallArgs),
    /// Search remote sources, browse or download compatible files, and identify server mods.
    Source(source::SourceArgs),
}

/// Canonical categorized subcommand layout shared by `mcpm mods`, `mcpm-server mods`, and `mcpm-tools server mods`.
pub(crate) const HELP_GROUPS: &[(&str, &[&str])] = &[
    ("Inspection", &["list", "info", "deps", "digest"]),
    ("Mod Management", &["install"]),
    ("Verification & Graph", &["check", "dep-graph"]),
    ("Remote Sources", &["source"]),
    ("Caching & Backup", &["cache"]),
    ("Other", &["help"]),
];

pub(crate) fn configure(command: clap::Command) -> clap::Command {
    let command = command.styles(crate::theme::get().clap_styles());
    crate::help::grouped_subcommands(command, HELP_GROUPS)
}

pub(super) fn run(
    args: ModsArgs,
    ssh: crate::ssh::SshArgs,
) -> Result<crate::commands::CommandOutcome> {
    let result = match args.command {
        ModsCommand::DepGraph(args) => dep_graph::run(args, ssh),
        ModsCommand::Check(args) => return check::run(args, ssh),
        ModsCommand::Cache(args) => cache::run(args, ssh),
        ModsCommand::List(args) => list::run(args, ssh),
        ModsCommand::Info(args) => info::run(args, ssh),
        ModsCommand::Deps(args) => deps::run(args, ssh),
        ModsCommand::Digest(args) => digest::run(args, ssh),
        ModsCommand::Install(args) => install::run(args, ssh),
        ModsCommand::Source(args) => source::run(args, ssh),
    };
    result.map(|()| crate::commands::CommandOutcome::Completed)
}
