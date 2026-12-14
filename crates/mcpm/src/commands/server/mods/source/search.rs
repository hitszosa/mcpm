//! Sends registered server context to Host project searches.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{CommandOutcome, source_support::search},
    help::Help,
};

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section("Search Expression", &search::expression_help())
        .section(
            "Query Behavior",
            &rich!(
                "
                - Minecraft version and loader default to the registered server (`-s`/`--server`); explicit filters override each default, and `--all-versions` disables automatic defaults without clearing explicit filters.
                - Without `--source`/`--sources`, configured default sources are queried independently without merging results.
                - With `--ssh` or a registered Remote workspace, server lookup and source requests run on the target host while the TUI stays local.
                "
            ),
        )
        .section("TUI Controls", &search::tui_controls_help())
        .section(
            "Examples",
            &rich!(
                "
                - `{server} mods source search create -s ./my-server`
                - `{server} mods source search \"Steam 'n' Rails\" --source curseforge --console`
                - `{server} mods source search create --all-versions`
                - `{server} mods source search create -g 1.21.1 --tsv -H --columns source,name,id`
                - `{server} mods source search create --json`
                "
            ),
        )
        .section(
            "Modes",
            &rich!(
                "
                - [TUI](primary) (terminal default): interactive multi-source search and file browser.
                - [Console](primary) (`--console` or explicit `-C`/`--columns`/`--column`): formatted project list.
                - [TSV](primary) (`--tsv` or redirected stdout): tab-separated rows (`-H`/`--headers` prints column names; `-C`/`--columns`/`--column` select columns).
                - [JSON](primary) (`--json`): JSON object containing query pagination metadata, `sources`, and `items`.
                "
            ),
        );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct ServerSearchArgs {
    #[command(flatten)]
    server: super::CompatibilityArgs,
    #[command(flatten)]
    search: search::SearchArgs,
}

pub(super) fn run(args: ServerSearchArgs, ssh: crate::ssh::SshArgs) -> Result<CommandOutcome> {
    let server = args.server.path.clone();
    search::run_server(args.search, server, |path| args.server.context(path), ssh)
}
