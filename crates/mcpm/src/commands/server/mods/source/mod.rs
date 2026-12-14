//! Server-scoped entry points for shared remote source commands.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, Subcommand, builder::StyledStr};
use kacco_rich::rich;

use crate::{commands::CommandOutcome, help::Help, ssh::SshArgs};

mod download;
mod files;
mod identify;
mod search;

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Overview",
        &rich!(
            "Queries configured remote mod sources (such as Modrinth and CurseForge) using the registered server's Minecraft version and loader by default. Use `{server} mods install` to install directly into the server's `mods/` directory, or `{server} mods source download` to save files elsewhere."
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct SourceArgs {
    #[command(subcommand)]
    command: SourceCommand,
}

#[derive(Subcommand, Debug)]
enum SourceCommand {
    /// Search projects compatible with the server's Minecraft version and loader (TUI, Console, TSV, JSON).
    Search(search::ServerSearchArgs),
    /// Browse compatible files by remote project ID or exact slug (TUI, Console, TSV, JSON).
    #[command(visible_alias = "file")]
    Files(files::ServerFilesArgs),
    /// Download compatible mod files using server version and loader defaults (Console, JSON).
    Download(download::ServerDownloadArgs),
    /// Identify selected server mods on configured remote sources (Console, TSV, JSON).
    Identify(identify::IdentifyArgs),
}

pub(super) fn run(args: SourceArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    match args.command {
        SourceCommand::Search(args) => search::run(args, ssh),
        SourceCommand::Files(args) => files::run(args, ssh),
        SourceCommand::Download(args) => download::run(args, ssh),
        SourceCommand::Identify(args) => identify::run(args, ssh),
    }
}

/// Server-derived defaults for remote compatibility queries.
#[derive(Args, Debug)]
struct CompatibilityArgs {
    /// Registered server directory; defaults to the current directory.
    #[arg(short = 's', long = "server", value_name = "PATH", default_value = ".")]
    path: PathBuf,
    /// Disable automatic compatibility defaults without clearing explicit filters.
    #[arg(long)]
    all_versions: bool,
}

impl CompatibilityArgs {
    fn context(self, path: PathBuf) -> kacco::operations::mods::source::server::Context {
        kacco::operations::mods::source::server::Context {
            path,
            default_version: !self.all_versions,
            default_loader: !self.all_versions,
        }
    }
}
