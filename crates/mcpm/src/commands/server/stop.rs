//! Auto-routed graceful stop CLI adapter delegating to `supports::managed::stop`.

use std::time::Duration;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco::operations::shim::StopWaitMode;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            TargetArgs, shim_support,
            stop::{self as managed_stop, StopRequest, StopWaitArg},
        },
    },
    help::{self, Help, NODE_ONLY_TAG},
    output::{self, server::stop as stop_output},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let node = &crate::program::roots().node;
    let mut help = Help::new();
    help.section(
        "Workspace Routing",
        &rich!(
            "
            - Automatically targets either a [Minecraft Server](primary) (sends `stop`) or a [Velocity Node](primary) (sends `shutdown`), or cancels a pending auto-restart.
            - By default, waits for `self` on Minecraft Server workspaces and `all` (Velocity plus cascaded cluster subnodes) on Velocity Node workspaces.
            - `-w all` [{NODE_ONLY_TAG}](warning) is rejected on Minecraft Server workspaces; use `{node} stop --help` for Velocity-specific details.
            "
        ),
    );
    help.section(
        "Behavior",
        &rich!(
            "
            - Wait modes (`-w`/`--wait`): [all](primary) [{NODE_ONLY_TAG}](warning) waits for Velocity and all cluster subnodes stopped by `onStop` policies; [self](primary) waits only for the target process; [none](primary) (or `-W`/`--no-wait`) returns immediately after dispatch.
            - Displays servers currently waiting to exit on terminal stderr; `Ctrl+C` stops waiting and detaches with exit code `130` while shutdown continues in the background.
            - Idempotent: exits `0` if the target is already stopped or has no managed run.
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
        help = help::inline(&rich!(
            "Wait mode (defaults to `self` for Server, `all` for Node): `self`, `none`, or `all` [{NODE_ONLY_TAG}](warning)"
        ))
    )]
    wait: Option<StopWaitArg>,
    #[arg(
        short = 'W',
        long,
        conflicts_with_all = ["wait", "timeout", "kill_on_timeout"],
        help = help::inline(&rich!(
            "Shorthand for `--wait none`: return after dispatching graceful stop without waiting"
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
    let format = output::resolve("stop", stop_output::MODE)?;
    let wait = if args.no_wait {
        Some(StopWaitMode::None)
    } else {
        args.wait.map(Into::into)
    };
    managed_stop::run(
        StopRequest {
            server: args.target.server,
            expected_domain: None,
            wait,
            timeout: args.timeout,
            kill_on_timeout: args.kill_on_timeout,
            format,
        },
        ssh,
    )
}
