//! Server-scoped remote Mod download reusing shared source download presentation.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, source_support::download},
    help::Help,
};

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Targets",
        &rich!(
            "
            - Each target accepts `[<source>:]<project>[@<version> | @file:<file_id>]`, where `<project>` is a platform project ID or exact slug; redirected stdin appends one target per line.
            - Minecraft version and loader default to the registered server (`-s`/`--server`); explicit filters override each default, and `--all-versions` disables automatic defaults.
            "
        ),
    )
    .section(
        "Behavior",
        &rich!(
            "
            - Use `-o`/`--output` for a single output file path or `-O`/`--output-dir` for an output directory (defaults to `.`); use `{server} mods install` to install directly into the server's `mods/` directory.
            - Pass `-n`/`--dry-run` to resolve targets and check filename collisions without creating directories or downloading bytes; supports `--ssh` and registered Remote workspaces.
            "
        ),
    )
    .section(
        "Examples",
        &rich!(
            "
            - `{server} mods source download sodium -O ./downloads`
            - `{server} mods source download sodium@mc1.21.1-0.6.0-fabric -o ./sodium.jar -n`
            - `{server} mods source download curseforge:238222 -s ./my-server -O ./downloads`
            - `{server} mods source download sodium@file:yaoBL9D9 -o ./sodium.jar -f`
            - `{server} mods source download sodium -O ./downloads --json`
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on TTY and non-TTY): download progress, file details, interactive disambiguation when an exact version matches multiple files on TTY, and a summary.
            - [JSON](primary) (`--json`): JSON object containing `destination`, `dry_run`, `summary`, `items` (`completed` / `failed` / `ambiguous` with embedded errors and candidates), and `notices`.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct ServerDownloadArgs {
    #[command(flatten)]
    server: super::CompatibilityArgs,
    #[command(flatten)]
    download: download::DownloadArgs,
}

pub(super) fn run(args: ServerDownloadArgs, ssh: crate::ssh::SshArgs) -> Result<CommandOutcome> {
    let server = args.server.path.clone();
    download::run_server_download(args.download, server, |path| args.server.context(path), ssh)
}
