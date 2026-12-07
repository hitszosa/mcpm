//! Read-only Velocity node status restricted strictly to Node workspaces.

use std::time::Duration;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco::workspace::HostDomain;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            TargetArgs,
            status::{self as managed_status, StatusRequest, parse_dynamic_interval},
        },
    },
    help::{self, Help},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Read-only: leaves the Velocity node unchanged without starting, stopping, restarting, or sending commands.
            - Requires the target directory to be a registered [Velocity Node](primary) workspace.
            - When `[cluster]` is configured in `node.toml`, traverses the cluster topology on demand unless `--no-graph` is passed.
            - `-d`/`--dynamic`: refreshes status repeatedly at `--interval` (default `1s`, fixed-delay after each query completes). In TUI mode, press `q`/`Esc`/`Ctrl+C` to exit (Velocity keeps running), `a` to attach to `Root` (or the first open cluster child), `r` to refresh immediately, or `Up`/`Down`/`PgUp`/`PgDn` to scroll.
            - Any valid status exits `0`, including stopped, crashed, and no managed run; lookup or communication errors exit non-zero.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Inline TUI](primary) (terminal default with `-d`/`--dynamic`): auto-sized inline Ratatui viewport preserving scrollback above; never enters the alternate screen.
            - [Console](primary) (default without `-d`, or `-d --no-ui`): human-readable Velocity node state, process, proxy bind port verification, Java TCP listeners, and (when `[cluster]` is configured) live cluster topology tree on terminal stdout.
            - [Raw](primary) (`--raw` or redirected stdout): 13 tab-separated columns for single-instance status, or a unified 17-column TSV graph (row 1 = root Velocity) when `[cluster]` is configured; with `-d`, emits blank-line-separated snapshots. Pass `-H`/`--headers` to include column names.
            "
        ),
    );
    help.finish()
}

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct StatusArgs {
    #[command(flatten)]
    target: TargetArgs,
    /// Continuously refresh Velocity node and cluster topology status.
    #[arg(short = 'd', long)]
    dynamic: bool,
    #[arg(
        long,
        requires = "dynamic",
        value_name = "DURATION",
        value_parser = parse_dynamic_interval,
        help = help::inline(&rich!(
            "Refresh interval for `--dynamic` polling (min `100ms`, default `1s`)"
        ))
    )]
    interval: Option<Duration>,
    /// Skip [cluster] topology traversal and show only this Velocity node's status.
    #[arg(long)]
    no_graph: bool,
    /// Disable the inline TUI in `--dynamic` mode and use Console/Raw output.
    #[arg(long)]
    no_ui: bool,
    /// Include column names in Raw output; ignored in TUI/Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

pub(super) fn run(args: StatusArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_status::run(
        StatusRequest {
            server: args.target.server,
            expected_domain: Some(HostDomain::Node),
            no_graph: args.no_graph,
            dynamic: args.dynamic,
            interval: args.interval,
            no_ui: args.no_ui,
            headers: args.headers,
            input_height: crate::config::get().server.attach.input_height,
        },
        ssh,
    )
}
