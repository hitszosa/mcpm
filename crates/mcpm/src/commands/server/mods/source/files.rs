//! Sends registered server context to Host file browsing.

use anyhow::Result;
use clap::Args;

use crate::commands::source_support::files;

#[derive(Args, Debug)]
#[command(
    after_help = format!("Modes: TUI (default in terminals), Console (--no-ui), Raw (--raw or redirected stdout); Remote supported through --ssh.\n\nEach target accepts [<source>:]<project>, where <project> is a remote project ID or exact slug; redirected stdin appends one per line.\nWithout --source/--sources, configured default sources are tried in order; explicit <source>: locks that source.\nWith --ssh, -s/--server and source requests run on the selected host; the UI remains local.\nMinecraft version and loader default to the registered server; explicit filters override each default.\nUse --all-versions to disable automatic defaults without clearing explicit filters. Multiple projects automatically use list output.\n\nExamples:\n  {server} mods source files sodium -s ./my-server\n  {server} mods source files 688231 --all-versions\n  {server} mods source files create -N --columns id,filename,dependencies\n  printf '%s\\n' modrinth:sodium curseforge:238222 | {server} mods source files -H", server = crate::program::roots().server)
)]
pub(super) struct ServerFilesArgs {
    #[command(flatten)]
    server: super::CompatibilityArgs,
    #[command(flatten)]
    files: files::FilesArgs,
}

pub(super) fn run(args: ServerFilesArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    let server = args.server.path.clone();
    files::run_server(args.files, server, |path| args.server.context(path), ssh)
}
