//! Top-level Velocity node reload CLI adapter delegating to `supports::managed::reload`.

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            TargetArgs,
            reload::{self as managed_reload, ReloadRequest},
        },
    },
    help::{Help, NODE_ONLY_TAG},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let server = &crate::program::roots().server;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - [{NODE_ONLY_TAG}](warning) Requires a registered [Velocity Node](primary) workspace (`node.toml`); targeting a Minecraft Server workspace returns a domain-mismatch error.
            - Without `[cluster]`: requires the proxy to be running and sends `velocity reload` over `stdin`.
            - With `[cluster]`: reconciles direct `[cluster.servers]` children in a single layer (never cascades `reload` to child Velocity nodes), synchronizes `velocity.toml` and cluster shutdown state, and sends `velocity reload` when the proxy is running.
            - Pass `--no-start` to reuse already-running children and skip starting stopped ones.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): human-readable reload summary and per-route outcomes on terminal stdout; non-fatal child issues on stderr.
            - [Raw](primary) (`--raw` or redirected stdout): deterministic 8-column TSV (`mode\\tproxy_reloaded\\troute\\taction\\taddress\\ttarget\\tdomain\\trun_id`); non-fatal issues on stderr.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `{server} reload ./proxy`

            `{server} reload ./proxy --no-start`
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct ReloadArgs {
    #[command(flatten)]
    target: TargetArgs,
    /// Reconcile running cluster children and routes without starting stopped servers.
    #[arg(long)]
    no_start: bool,
}

pub(super) fn run(args: ReloadArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_reload::run(
        ReloadRequest {
            server: args.target.server,
            expected_domain: None,
            no_start: args.no_start,
        },
        ssh,
    )
}
