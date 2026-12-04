//! Sends registered server context to Host project searches.

use anyhow::Result;
use clap::Args;

use crate::commands::source_support::search;

#[derive(Args, Debug)]
#[command(
    after_help = format!("Modes: TUI (default in terminals), Console (--no-ui), Raw (--raw or redirected stdout); Remote supported through --ssh.\n\nQUERY accepts keywords followed by @version VALUE and @loader VALUE.\nUse (A | B) for alternatives and * to clear a field; quote the whole expression.\nFields override explicit options and server defaults. Omit QUERY to browse.\nWithout --source/--sources, configured default sources are queried independently.\nWith --ssh, -s/--server and source requests run on the selected host; the UI remains local.\nMinecraft version and loader default to the registered server; explicit filters override each default.\nUse --all-versions to disable automatic defaults without clearing explicit filters. Enter on a result opens files on that source with the same filters; Esc returns.\nTUI: / edits the top search field; Enter submits, Esc discards edits. [/] or 1-9 switches source tabs.\nValue suggestions: Up/Down selects, Enter/Tab inserts, Esc closes; Enter again searches.\nLoader suggestions: Forge, NeoForge, Fabric. Versions load independently for each source tab.\nVersion catalogs are cached per source for this session; Ctrl-R retries failed loads.\nTab switches Search / Results / Details.\nDetails: Up/Down selects a field, c copies its full value, Enter expands/collapses.\n\nExamples:\n  {server} mods source search create -s ./my-server\n  {server} mods source search \"Steam 'n' Rails\" --source curseforge -N\n  {server} mods source search create --all-versions\n  {server} mods source search create -g 1.21.1 -H --columns source,name,id", server = crate::program::roots().server)
)]
pub(super) struct ServerSearchArgs {
    #[command(flatten)]
    server: super::CompatibilityArgs,
    #[command(flatten)]
    search: search::SearchArgs,
}

pub(super) fn run(args: ServerSearchArgs, ssh: crate::ssh::SshArgs) -> Result<()> {
    let server = args.server.path.clone();
    search::run_server(args.search, server, |path| args.server.context(path), ssh)
}
