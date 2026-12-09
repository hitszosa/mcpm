//! Sends registered server context to Host file browsing.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, source_support::files},
    help::Help,
};

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Targets",
        &rich!(
            "
            - Each target accepts `[<source>:]<project>`, where `<project>` is a platform project ID or exact slug; redirected stdin appends one target per line.
            - Without `<source>:`, configured default sources are tried in order; an explicit `<source>:` locks that source (must be among the active sources).
            - Minecraft version and loader default to the registered server (`-s`/`--server`); explicit filters override each default, and `--all-versions` disables automatic defaults without clearing explicit filters.
            - With `--ssh` or a registered Remote workspace, server lookup and source requests run on the target host while the TUI stays local.
            "
        ),
    )
    .section("TUI Controls", &files::tui_controls_help())
    .section(
        "Examples",
        &rich!(
            "
            - `{server} mods source files sodium -s ./my-server`
            - `{server} mods source files 688231 --all-versions`
            - `{server} mods source files create --console --columns id,filename,dependencies`
            - `printf '%s\\n' modrinth:sodium curseforge:238222 | {server} mods source files --tsv -H`
            - `{server} mods source files sodium --json`
            "
        ),
    )
    .section(
        "Modes",
        &rich!(
            "
            - [TUI](primary) (terminal default for a single project): interactive file browser.
            - [Console](primary) (`--console`, multiple projects, or explicit `-C`/`--columns`/`--column`): formatted file list.
            - [TSV](primary) (`--tsv` or redirected stdout): tab-separated rows (`-H`/`--headers` prints column names; `-C`/`--columns`/`--column` select columns).
            - [JSON](primary) (`--json`): JSON object containing pagination metadata, `projects`, and `items`.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct ServerFilesArgs {
    #[command(flatten)]
    server: super::CompatibilityArgs,
    #[command(flatten)]
    files: files::FilesArgs,
}

pub(super) fn run(args: ServerFilesArgs, ssh: crate::ssh::SshArgs) -> Result<CommandOutcome> {
    let server = args.server.path.clone();
    files::run_server(args.files, server, |path| args.server.context(path), ssh)
}
