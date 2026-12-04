//! Clap dispatch for standalone remote mod source commands.

use anyhow::Result;
use clap::{Args, Subcommand, builder::StyledStr};
use mcpm_rich::rich;

use crate::{
    commands::source_support::{download, files, identify, search},
    help::Help,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Overview",
        &rich!(
            "Queries configured remote mod sources (such as Modrinth and CurseForge) to search projects, inspect compatible releases, download verified archives, and identify local mod files. Supports remote execution via [--ssh](important)."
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
    /// Search Minecraft mods; browse interactively or emit TSV with --raw.
    Search(search::SearchArgs),
    /// List published files by project ID or exact slug; stdin accepts one per line.
    #[command(visible_alias = "file")]
    Files(files::FilesArgs),
    /// Download verified mod files by project ID or exact slug (Console, Raw).
    Download(download::DownloadArgs),
    /// Identify files with source providers on the local or SSH execution host; stdin accepts one path per line.
    Identify(identify::IdentifyArgs),
}

pub(super) fn run(args: SourceArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    match args.command {
        SourceCommand::Search(args) => search::run(args, ssh),
        SourceCommand::Files(args) => files::run(args, ssh),
        SourceCommand::Download(args) => download::run(args, ssh),
        SourceCommand::Identify(args) => identify::run(args, ssh),
    }
}
