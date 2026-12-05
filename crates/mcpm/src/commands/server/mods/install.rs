//! Installs remote mods into a registered modded server's `mods/` directory by reusing `mod.source.download`.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{commands::source_support::download, help::Help};

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Targets",
        &rich!(
            "
            - Each target accepts `[<source>:]<project>[@<version> | @file:<file_id>]`, where `<project>` is a platform project ID or exact slug; redirected stdin appends one target per line.
            - By default, installs the newest compatible file; pass `@<version>` (or `--mod-version`) for exact version matching, or `@file:<file_id>` (or `--file-id`) to pin a specific publication.
            "
        ),
    )
    .section(
        "Behavior",
        &rich!(
            "
            - Installs into the registered server's `mods/` directory using its declared loader and Minecraft version. Pass `-g`/`--game-version` to override the Minecraft version filter, `--all-versions` to relax only the Minecraft version filter, or `--name` for a custom filename (single target only).
            - Pass `-n`/`--dry-run` to resolve targets and check filename collisions without creating directories or writing files.
            - After installing, stderr notices report upstream required dependencies omitted from the batch and warn if another enabled `.jar` in `mods/` declares the same top-level mod ID. Supports `--ssh` and registered Remote workspaces.
            "
        ),
    )
    .section(
        "Examples",
        &rich!(
            "
            - `{server} mods install sodium lithium`
            - `{server} mods install sodium@mc1.21.1-0.6.0-fabric --name sodium.jar -n`
            - `{server} mods install curseforge:238222 -s ./my-server`
            - `{server} mods install sodium@file:yaoBL9D9 -f`
            - `printf '%s\\n' sodium lithium | {server} mods install`
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (terminal default): install progress, file details, interactive disambiguation when an exact version matches multiple files, and a summary.
            - [Raw](primary) (`--raw` or redirected stdout): 9-column TSV (`input`, `source`, `project_id`, `project_name`, `version`, `file_id`, `filename`, `size`, `path`); `-H`/`--headers` prints column names.
            "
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
    #[arg(short = 'g', long, help_heading = "Query options")]
    game_version: Option<String>,
    /// Custom filename inside the server's mods/ directory (requires exactly one target).
    #[arg(long, value_name = "FILENAME", help_heading = "Output options")]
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
