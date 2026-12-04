//! Server-scoped remote Mod download reusing shared source download presentation.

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
            "- [Console](important) (default in a terminal): download progress, formatted file details, interactive selection when an exact mod version matches multiple files, and a summary.\n\
             - [Raw](important) ([--raw](important) or redirected stdout): 9-column TSV (`input`, `source`, `project_id`, `project_name`, `version`, `file_id`, `filename`, `size`, `path`). Pass [-H/--headers](important) for column names."
        ),
    )
    .section(
        "Targets",
        &rich!(
            "Each target accepts `[<source>:]<project>[@<version> | @file:<file_id>]`, where `<project>` is a platform Project ID or exact slug. Redirected stdin appends one target per line. Minecraft version and loader default to the registered server; explicit filters override each default, and [--all-versions](important) disables automatic defaults."
        ),
    )
    .section(
        "Behavior",
        &rich!(
            "Use [-o/--output](important) for a single output file path or [-O/--output-dir](important) for an output directory (defaults to `.`). Use `{server} mods install` to install directly into the server's `mods/` directory. Pass [-n/--dry-run](important) to resolve targets and check local filename collisions without creating directories or writing files. Supports remote servers via [--ssh](important) or a registered Remote workspace."
        ),
    )
    .section(
        "Examples",
        &rich!(
            "- `{server} mods source download sodium -O ./downloads`\n\
             - `{server} mods source download sodium@mc1.21.1-0.6.0-fabric -o ./sodium.jar -n`\n\
             - `{server} mods source download curseforge:238222 -s ./my-server -O ./downloads`\n\
             - `{server} mods source download sodium@file:yaoBL9D9 -o ./sodium.jar -f`"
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

pub(super) fn run(args: ServerDownloadArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    let server = args.server.path.clone();
    download::run_server_download(args.download, server, |path| args.server.context(path), ssh)
}
