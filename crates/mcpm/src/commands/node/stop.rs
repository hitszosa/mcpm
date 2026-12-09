//! Graceful Velocity node shutdown CLI adapter delegating to `supports::managed::stop`.

use std::time::Duration;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco::{operations::shim::StopWaitMode, workspace::HostDomain};
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            TargetArgs, shim_support,
            stop::{self as managed_stop, StopRequest, StopWaitArg},
        },
    },
    help::{self, Help},
    output::{self, node::stop as stop_output},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Sends Velocity's graceful `shutdown` command to a running node, or cancels a pending auto-restart.
            - Wait modes (`-w`/`--wait`): [all](primary) (default) waits for Velocity and all cluster subnodes stopped by `onStop` policies; [self](primary) waits only for this Velocity node; [none](primary) (or `-W`/`--no-wait`) returns immediately after dispatch.
            - Displays servers currently waiting to exit on terminal stderr; `Ctrl+C` stops waiting and detaches with exit code `130` while shutdown continues in the background.
            - Idempotent: exits `0` if the node (and, in `all` mode, its cascaded subnodes) has already stopped or has no managed run.
            - Exceeding `--timeout` lists all servers that have not exited and fails without force-killing unless `--kill-on-timeout` is passed explicitly.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on terminals and redirected output): live waiting list and timeout warnings on stderr, concise stop summary (including idempotent notices and escalated subnodes) on stdout.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`action`, `state`, `domain`, `run_id`, `cancelled_restart`, `root_killed_on_timeout`, `subnodes_stopped`, `killed_subnodes`, `exit`); `stderr` stays empty on success.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct StopArgs {
    #[command(flatten)]
    target: TargetArgs,
    #[arg(
        short = 'w',
        long,
        value_enum,
        value_name = "MODE",
        default_value = "all",
        help = help::inline(&rich!(
            "Wait mode: `all` waits for Velocity and cascaded subnodes, `self` waits only for Velocity, `none` returns immediately"
        ))
    )]
    wait: StopWaitArg,
    #[arg(
        short = 'W',
        long,
        conflicts_with_all = ["wait", "timeout", "kill_on_timeout"],
        help = help::inline(&rich!(
            "Shorthand for `--wait none`: return after dispatching `shutdown` without waiting"
        ))
    )]
    no_wait: bool,
    #[arg(
        short = 't',
        long,
        value_name = "DURATION",
        value_parser = shim_support::parse_duration,
        help = help::inline(&rich!(
            "Maximum total wait duration before failing (e.g. `30s`, `2m`, `1m30s`, `500ms`)"
        ))
    )]
    timeout: Option<Duration>,
    #[arg(
        long,
        requires = "timeout",
        help = help::inline(&rich!("Escalate remaining unexited targets to force-kill if waiting exceeds `--timeout`"))
    )]
    kill_on_timeout: bool,
}

pub(super) fn run(args: StopArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("node stop", stop_output::MODE)?;
    let wait = if args.no_wait {
        StopWaitMode::None
    } else {
        args.wait.into()
    };
    managed_stop::run(
        StopRequest {
            server: args.target.server,
            expected_domain: Some(HostDomain::Node),
            wait: Some(wait),
            timeout: args.timeout,
            kill_on_timeout: args.kill_on_timeout,
            format,
        },
        ssh,
    )
}
