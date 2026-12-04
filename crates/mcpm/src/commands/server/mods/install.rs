//! Installs remote mods into a registered modded server's `mods/` directory by reusing `mod.source.download`.

use std::path::PathBuf;

use anyhow::Result;
use clap::Args;

use crate::commands::source_support::download;

#[derive(Args, Debug)]
#[command(
    after_help = format!("Modes: Console and Raw (--raw or redirected stdout); Remote supported through --ssh.\n\nEach target accepts [<source>:]<project>[@<version> | @file:<file_id>], where <project> is a platform Project ID or exact slug. Redirected stdin appends one target per line.\nAlways installs into the registered server's mods/ directory on the execution host using the server's declared loader.\nBy default the newest compatible file is installed. Specify @<version> (or --mod-version) for exact mod version matching, or @file:<file_id> (or --file-id) to pin an exact publication.\nWhen an exact mod version matches multiple files, Console prompts to select one and Raw lists the candidates and fails.\nBy default each file keeps its provider filename; pass --name to set a custom filename inside mods/ (single target only).\nMinecraft version defaults to the registered server; pass --game-version to override it or --all-versions to relax only the Minecraft version filter while keeping the server's loader.\nWithout --source/--sources, configured default sources are tried in order.\n\nExamples:\n  {server} mods install sodium lithium\n  {server} mods install sodium@mc1.21.1-0.6.0-fabric --name sodium.jar\n  {server} mods install curseforge:238222 --server ./my-server\n  {server} mods install sodium@file:yaoBL9D9 --force\n  printf '%s\\n' sodium lithium | {server} mods install", server = crate::program::roots().server)
)]
pub(super) struct InstallArgs {
    /// Registered server directory; defaults to the current directory.
    #[arg(short = 's', long = "server", value_name = "PATH", default_value = ".")]
    server: PathBuf,
    /// Disable automatic Minecraft version filtering while still requiring the server's declared loader.
    #[arg(long)]
    all_versions: bool,
    /// Override the server's default Minecraft version filter when no explicit file ID is specified.
    #[arg(short = 'g', long)]
    game_version: Option<String>,
    /// Custom filename inside the server's mods/ directory (requires exactly one target).
    #[arg(long, value_name = "FILENAME")]
    name: Option<String>,
    #[command(flatten)]
    common: download::CommonArgs,
}

pub(super) fn run(args: InstallArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    download::run_server_install(
        args.common,
        args.game_version,
        args.name,
        args.server,
        args.all_versions,
        ssh,
    )
}
