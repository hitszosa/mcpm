//! Server-scoped mod commands that resolve inputs through registered server metadata.

use anyhow::Result;
use clap::{Args, Subcommand};

mod cache;
mod check;
mod dep_graph;
mod deps;
mod digest;
mod disable;
mod enable;
mod graph_input;
mod info;
mod input;
mod inspection;
mod install;
mod list;
mod remove;
mod source;

#[derive(Args, Debug)]
#[command(defer(|cmd| crate::help::Layout::new().subcommands(HELP_GROUPS).apply(cmd)))]
pub(super) struct ModsArgs {
    #[command(subcommand)]
    command: ModsCommand,
}

#[derive(Subcommand, Debug)]
enum ModsCommand {
    /// Build and view dependency graphs for a registered server.
    DepGraph(dep_graph::DepGraphArgs),
    /// Check server mod dependencies and report problems (Console, TSV, JSON).
    Check(check::CheckArgs),
    /// Browse and list server mods using the declared loader (TUI, Console, TSV, JSON).
    List(list::ListArgs),
    /// Cache server mod archives and metadata using the declared loader (Console, JSON).
    Cache(cache::CacheArgs),
    /// Show metadata and dependencies of server mod files (Console, JSON).
    Info(info::InfoArgs),
    /// Show direct dependency declarations from server mod files (Console, TSV, JSON).
    Deps(deps::DepsArgs),
    /// Compute file size and digests for selected server mod archives (Console, TSV, JSON).
    Digest(digest::DigestArgs),
    /// Install remote mods directly into the server's mods directory (Console, JSON).
    Install(install::InstallArgs),
    /// Enable disabled server mod files (.jar.disabled -> .jar) with dependency checks (Console, JSON).
    Enable(enable::EnableArgs),
    /// Disable enabled server mod files (.jar -> .jar.disabled) with dependency checks (Console, JSON).
    Disable(disable::DisableArgs),
    /// Safely remove server mod files with dependency and confirmation checks (Console, JSON).
    #[command(visible_alias = "rm")]
    Remove(remove::RemoveArgs),
    /// Search remote sources, browse or download compatible files, and identify server mods.
    Source(source::SourceArgs),
}

/// Canonical categorized subcommand layout shared by `mcpm mods`, `mcpm-server mods`, and `mcpm-tools server mods`.
const HELP_GROUPS: crate::help::SubcommandGroups = &[
    ("Inspection", &["list", "info", "deps", "digest"]),
    ("Mod Management", &["install", "enable", "disable", "remove"]),
    ("Verification & Graph", &["check", "dep-graph"]),
    ("Remote Sources", &["source"]),
    ("Caching & Backup", &["cache"]),
    ("Other", &["help"]),
];

pub(super) fn run(
    args: ModsArgs,
    ssh: crate::ssh::SshArgs,
) -> Result<crate::commands::CommandOutcome> {
    let result = match args.command {
        ModsCommand::DepGraph(args) => dep_graph::run(args, ssh),
        ModsCommand::Check(args) => return check::run(args, ssh),
        ModsCommand::Cache(args) => return cache::run(args, ssh),
        ModsCommand::List(args) => list::run(args, ssh),
        ModsCommand::Info(args) => info::run(args, ssh),
        ModsCommand::Deps(args) => deps::run(args, ssh),
        ModsCommand::Digest(args) => return digest::run(args, ssh),
        ModsCommand::Install(args) => return install::run(args, ssh),
        ModsCommand::Enable(args) => return enable::run(args, ssh),
        ModsCommand::Disable(args) => return disable::run(args, ssh),
        ModsCommand::Remove(args) => return remove::run(args, ssh),
        ModsCommand::Source(args) => return source::run(args, ssh),
    };
    result.map(|()| crate::commands::CommandOutcome::Completed)
}
