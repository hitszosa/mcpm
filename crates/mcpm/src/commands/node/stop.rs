//! Graceful Velocity node shutdown CLI adapter delegating to `supports::managed::stop`.

use std::time::Duration;

use anyhow::Result;
use clap::{Args, builder::StyledStr};
use kacco::workspace::HostDomain;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            TargetArgs, shim_support,
            stop::{self as managed_stop, StopRequest},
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
            - Sends Velocity's graceful `shutdown` command to a running node, or cancels a pending auto-restart.
            - Waits until Java exits by default; pass `-W`/`--no-wait` to return immediately after dispatch.
            - Idempotent: exits `0` if the node is already stopped or has no managed run.
            - Exceeding `--timeout` fails without force-killing unless `--kill-on-timeout` is passed explicitly.
            - `Ctrl+C` cancels waiting with exit code `130` without escalating to force-kill.
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): concise stop result on terminal stdout; idempotent notices on stderr.
            - [Raw](primary) (`--raw` or redirected stdout): tab-separated `action\\tstate\\trun_id\\tdetail`.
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
        short = 'W',
        long,
        conflicts_with_all = ["timeout", "kill_on_timeout"],
        help = help::inline(&rich!(
            "Return after dispatching graceful `shutdown` without waiting for Java to exit"
        ))
    )]
    no_wait: bool,
    #[arg(
        short = 't',
        long,
        value_name = "DURATION",
        value_parser = shim_support::parse_duration,
        help = help::inline(&rich!(
            "Maximum wait duration before failing (e.g. `30s`, `2m`, `1m30s`, `500ms`)"
        ))
    )]
    timeout: Option<Duration>,
    #[arg(
        long,
        requires = "timeout",
        help = help::inline(&rich!("Escalate to force-kill if waiting exceeds `--timeout`"))
    )]
    kill_on_timeout: bool,
}

pub(super) fn run(args: StopArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    managed_stop::run(
        StopRequest {
            server: args.target.server,
            expected_domain: Some(HostDomain::Node),
            no_wait: args.no_wait,
            timeout: args.timeout,
            kill_on_timeout: args.kill_on_timeout,
        },
        ssh,
    )
}
