//! Commands for inspecting local and remote mods and searching remote mod sources.

use anyhow::Result;
use clap::{Args, Subcommand};

mod backup;
mod cache;
mod check;
mod dep_graph;
mod deps;
mod digest;
mod disable;
mod enable;
mod info;
mod inspection;
mod list;
mod remove;
mod source;

#[derive(Args, Debug)]
#[command(defer(|cmd| crate::help::Layout::new().subcommands(HELP_GROUPS).apply(cmd)))]
pub(crate) struct ModsArgs {
    #[command(subcommand)]
    command: ModsCommand,
}

#[derive(Subcommand, Debug)]
enum ModsCommand {
    /// Create, verify, compare, checksum, apply and delete mod file backups.
    Backup(backup::BackupArgs),
    /// Store selected mod files and identification metadata (Console, JSON).
    Cache(cache::CacheArgs),
    /// Check mod dependencies and duplicate top-level mods in a directory (Console, TSV, JSON).
    Check(check::CheckArgs),
    /// Build, view, and summarize mod dependency graphs.
    DepGraph(dep_graph::DepGraphArgs),
    /// Show direct dependency declarations (Console, TSV, JSON).
    Deps(deps::DepsArgs),
    /// Compute file size and digests on the local or SSH host (Console, TSV, JSON).
    Digest(digest::DigestArgs),
    /// Disable enabled mod files (.jar -> .jar.disabled) with dependency checks (Console, JSON).
    Disable(disable::DisableArgs),
    /// Enable disabled mod files (.jar.disabled -> .jar) with dependency checks (Console, JSON).
    Enable(enable::EnableArgs),
    /// Show metadata and dependencies (Console, JSON).
    Info(info::InfoArgs),
    /// Browse and list mod files (TUI, Console, TSV, JSON).
    List(list::ListArgs),
    /// Safely remove mod files with dependency and confirmation checks (Console, JSON).
    #[command(visible_alias = "rm")]
    Remove(remove::RemoveArgs),
    /// Search remote mod sources, browse or download files, and identify archives.
    Source(source::SourceArgs),
}

/// Canonical categorized subcommand layout for `mcpm-tools mods`.
const HELP_GROUPS: crate::help::SubcommandGroups = &[
    ("Inspection", &["list", "info", "deps", "digest"]),
    ("Mod Management", &["enable", "disable", "remove"]),
    ("Verification & Graph", &["check", "dep-graph"]),
    ("Remote Sources", &["source"]),
    ("Caching & Backup", &["cache", "backup"]),
    ("Other", &["help"]),
];

pub(crate) fn run(
    args: ModsArgs,
    ssh: crate::ssh::SshArgs,
) -> Result<crate::commands::CommandOutcome> {
    let result = match args.command {
        ModsCommand::Cache(args) => return cache::run(args, ssh),
        ModsCommand::Check(args) => return check::run(args, ssh),
        ModsCommand::Backup(args) => return backup::run(args, ssh),
        ModsCommand::DepGraph(args) => dep_graph::run(args, ssh),
        ModsCommand::Deps(args) => deps::run(args, ssh),
        ModsCommand::Digest(args) => return digest::run(args, ssh),
        ModsCommand::Disable(args) => return disable::run(args, ssh),
        ModsCommand::Enable(args) => return enable::run(args, ssh),
        ModsCommand::Info(args) => info::run(args, ssh),
        ModsCommand::List(list) => list::run(list, ssh),
        ModsCommand::Remove(args) => return remove::run(args, ssh),
        ModsCommand::Source(args) => return source::run(args, ssh),
    };
    result.map(|()| crate::commands::CommandOutcome::Completed)
}
