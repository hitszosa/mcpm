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
    output::{self, TsvArgs, server::status as status_output},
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
    #[command(flatten)]
    tsv: TsvArgs<status_output::Column>,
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
            - [Console](primary) (default without `-d`, or `-d --console`): styled state, process, ports, and cluster tree on TTY, or plain untruncated `key: value` output when redirected.
            - [TSV](primary) (`--tsv` or redirected stdout): unified 27-column schema (default 15 columns for Server, 13 for single Velocity Node, 17 for Velocity cluster topology); with `-d`, emits blank-line-separated snapshots. Supports `-H`/`--headers` and `--columns`/`--column`.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`mode: \"single\" | \"cluster\"`); with `-d`, emits one compact NDJSON snapshot per refresh frame and flushes immediately; single-frame refresh errors emit a single-line JSON error envelope on `stderr`.
            "
        ),
    );
    help.finish()
}

pub(super) fn run(args: StatusArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = if args.dynamic {
        output::resolve_with_stdin_tui("status --dynamic", status_output::DYNAMIC_MODE)?
    } else {
        output::resolve("status", status_output::MODE)?
    };
    managed_status::run(
        StatusRequest {
            server: args.target.server,
            expected_domain: None,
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
