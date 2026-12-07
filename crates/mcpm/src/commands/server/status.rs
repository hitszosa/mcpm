//! Read-only managed workspace status auto-routing between Minecraft Server and Velocity Node.

use std::time::Duration;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            TargetArgs,
            status::{self as managed_status, StatusRequest, parse_dynamic_interval},
        },
    },
    help::{self, Help, NODE_ONLY_TAG},
    ssh::SshArgs,
};

#[derive(Args, Debug)]
#[command(after_help = after_help())]
pub(super) struct StatusArgs {
    #[command(flatten)]
    target: TargetArgs,
    #[arg(
        short = 'd',
        long,
        help = help::inline(&rich!(
            "Continuously refresh Velocity node/cluster status [{NODE_ONLY_TAG}](warning)"
        ))
    )]
    dynamic: bool,
    #[arg(
        long,
        requires = "dynamic",
        value_name = "DURATION",
        value_parser = parse_dynamic_interval,
        help = help::inline(&rich!(
            "Refresh interval for `--dynamic` polling (min `100ms`, default `1s`) [{NODE_ONLY_TAG}](warning)"
        ))
    )]
    interval: Option<Duration>,
    #[arg(
        long,
        help = help::inline(&rich!(
            "Skip `[cluster]` topology traversal and show only the root Velocity node [{NODE_ONLY_TAG}](warning)"
        ))
    )]
    no_graph: bool,
    /// Disable the inline TUI in `--dynamic` mode and use Console/Raw output.
    #[arg(long)]
    no_ui: bool,
    /// Include column names in Raw output; ignored in TUI/Console.
    #[arg(short = 'H', long)]
    headers: bool,
}

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Read-only: leaves the workspace unchanged without starting, stopping, restarting, or sending commands.
            - Automatically formats either a [Minecraft Server](primary) or [Velocity Node](primary) workspace according to its host domain; Velocity nodes with `[cluster]` render the live topology graph unless `--no-graph` is passed.
            - `-d`/`--dynamic` (Velocity Node only): refreshes status repeatedly at `--interval` (default `1s`, fixed-delay after each query completes). In TUI mode, press `q`/`Esc`/`Ctrl+C` to exit (Velocity keeps running), `a` to attach to `Root` (or the first open cluster child), `r` to refresh immediately, or `Up`/`Down`/`PgUp`/`PgDn` to scroll.
            - Any valid status exits `0`, including stopped, crashed, and no managed run; lookup or communication errors exit non-zero.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Inline TUI](primary) (terminal default with `-d`/`--dynamic`): auto-sized inline Ratatui viewport preserving scrollback above; never enters the alternate screen.
            - [Console](primary) (default without `-d`, or `-d --no-ui`): human-readable state, process, ports, and domain details (plus cluster topology tree when `[cluster]` is configured) on terminal stdout.
            - [Raw](primary) (`--raw` or redirected stdout): tab-separated columns (15 for Server, 13 for single Velocity Node, 17 for Velocity cluster topology); with `-d`, emits blank-line-separated snapshots. Pass `-H`/`--headers` to include column names.
            "
        ),
    );
    help.finish()
}

pub(super) fn run(args: StatusArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_status::run(
        StatusRequest {
            server: args.target.server,
            expected_domain: None,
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
