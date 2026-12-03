//! Server-scoped remote Mod download reusing shared source download presentation.

use anyhow::Result;
use clap::Args;

use crate::commands::source_support::download;

#[derive(Args, Debug)]
#[command(
    after_help = format!("Modes: Console and Raw (--raw or redirected stdout); Remote supported through --ssh.\n\nEach target accepts [<source>:]<project>[@<version> | @file:<file_id>], where <project> is a platform Project ID or exact slug. Redirected stdin appends one target per line.\nMinecraft version and loader default to the registered server; explicit filters override each default, and --all-versions disables automatic defaults.\nSpecify @<version> (or --mod-version) for exact mod version matching, or @file:<file_id> (or --file-id) to pin an exact publication.\nWhen an exact mod version matches multiple files, Console prompts to select one and Raw lists the candidates and fails.\nUse -o/--output for a single output file path or -O/--output-dir for an output directory (defaults to .); use `{server} mods install` to install directly into the server's mods/ directory.\n\nExamples:\n  {server} mods source download sodium -O ./downloads\n  {server} mods source download sodium@mc1.21.1-0.6.0-fabric -o ./sodium.jar\n  {server} mods source download curseforge:238222 --server ./my-server -O ./downloads\n  {server} mods source download sodium@file:yaoBL9D9 -o ./sodium.jar --force", server = crate::program::roots().server)
)]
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
