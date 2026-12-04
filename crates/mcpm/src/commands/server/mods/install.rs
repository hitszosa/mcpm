//! Installs remote mods into a registered modded server's `mods/` directory by reusing `mod.source.download`.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use mcpm_rich::rich;

use crate::{commands::source_support::download, help::Help};

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Modes",
        &rich!(
            "- [Console](important) (default in a terminal): install progress, formatted file details, interactive selection when an exact mod version matches multiple files, and a summary.\n\
             - [Raw](important) ([--raw](important) or redirected stdout): 9-column TSV (`input`, `source`, `project_id`, `project_name`, `version`, `file_id`, `filename`, `size`, `path`). Pass [-H/--headers](important) for column names."
        ),
    )
    .section(
        "Targets",
        &rich!(
            "Each target accepts `[<source>:]<project>[@<version> | @file:<file_id>]`, where `<project>` is a platform Project ID or exact slug. Redirected stdin appends one target per line. By default the newest compatible file is installed; pass `@<version>` (or [--mod-version](important)) for exact version matching, or `@file:<file_id>` (or [--file-id](important)) to pin a specific publication."
        ),
    )
    .section(
        "Behavior",
        &rich!(
            "Installs into the registered server's `mods/` directory using its declared loader and Minecraft version. Pass [-g/--game-version](important) to override the Minecraft version filter or [--all-versions](important) to relax only the Minecraft version filter. Pass [--name](important) to set a custom filename inside `mods/` (single target only).\n\n\
             Pass [-n/--dry-run](important) to resolve targets and check local filename collisions without creating directories or writing files. After installing, notices on stderr report upstream required dependencies not requested in the same batch and warn if another enabled `.jar` in `mods/` declares the same top-level mod ID. Supports remote servers via [--ssh](important) or a registered Remote workspace."
        ),
    )
    .section(
        "Examples",
        &rich!(
            "- `{server} mods install sodium lithium`\n\
             - `{server} mods install sodium@mc1.21.1-0.6.0-fabric --name sodium.jar -n`\n\
             - `{server} mods install curseforge:238222 -s ./my-server`\n\
             - `{server} mods install sodium@file:yaoBL9D9 -f`\n\
             - `printf '%s\\n' sodium lithium | {server} mods install`"
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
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
