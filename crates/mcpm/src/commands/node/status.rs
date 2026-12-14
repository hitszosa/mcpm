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
    output::{self, TsvArgs, node::status as status_output},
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
            - [Console](primary) (default without `-d`, or `-d --console`): styled Velocity node state, proxy port verification, Java TCP listeners, and cluster topology tree on TTY, or plain untruncated `key: value` output when redirected.
            - [TSV](primary) (`--tsv` or redirected stdout): unified 27-column schema (default 13 columns for single Velocity Node, or 17 columns for cluster topology with row 1 = root Velocity); with `-d`, emits blank-line-separated snapshots. Supports `-H`/`--headers` and `--columns`/`--column`.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`mode: \"single\" | \"cluster\"`); with `-d`, emits one compact NDJSON snapshot per refresh frame and flushes immediately; single-frame refresh errors emit a single-line JSON error envelope on `stderr`.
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
    #[command(flatten)]
    tsv: TsvArgs<status_output::Column>,
}

pub(super) fn run(args: StatusArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = if args.dynamic {
        output::resolve_with_stdin_tui("node status --dynamic", status_output::DYNAMIC_MODE)?
    } else {
        output::resolve("node status", status_output::MODE)?
    };
    managed_status::run(
        StatusRequest {
            server: args.target.server,
            expected_domain: Some(HostDomain::Node),
            no_graph: args.no_graph,
            dynamic: args.dynamic,
            interval: args.interval,
            tsv: args.tsv,
            input_height: crate::config::get().server.attach.input_height,
            format,
        },
        ssh,
    )
}
