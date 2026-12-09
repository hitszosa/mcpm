//! Event-driven read-only wait CLI adapter for Velocity nodes delegating to `supports::managed::wait`.

use std::time::Duration;

use anyhow::Result;
use clap::{Args, ValueEnum, builder::StyledStr};
use kacco::workspace::HostDomain;
use kacco_rich::rich;

use crate::{
    commands::{
        CommandOutcome,
        supports::managed::{
            TargetArgs,
            shim_support::{self, WaitTarget},
            wait::{self as managed_wait, WaitRequest},
        },
    },
    help::{self, Help},
    output::{self, node::wait as wait_output},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let roots = crate::program::roots();
    let node = &roots.node;
    let server = &roots.server;
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Read-only: requires a registered [Velocity Node](primary) workspace and exposes only Velocity states (use `{server} wait` for auto-routing).
            - Waiting for [done](primary) fails immediately if there is no managed run or if Java exits before reaching `Done`.
            - Waiting for [exited](primary) succeeds immediately if Java has already exited or no managed run is active.
            - `Ctrl+C` cancels waiting with exit code `130` without affecting the node.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `{node} wait -u done --timeout 2m`

            `{node} wait ./proxy -u exited`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary) (default on terminals and redirected output): concise status line once the target state is reached.
            - [JSON](primary) (`--json`): outputs a single JSON Object (`target`, `domain`, `server`, `run_id`, `state`, `stage`, `rcon_status`, `exit`); `stderr` stays empty on success.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct WaitArgs {
    #[command(flatten)]
    target: TargetArgs,
    /// Target Velocity node state to wait for.
    #[arg(short = 'u', long, value_enum, value_name = "STATE")]
    until: NodeWaitCondition,
    #[arg(
        short = 't',
        long,
        value_name = "DURATION",
        value_parser = shim_support::parse_duration,
        help = help::inline(&rich!(
            "Maximum wait duration before failing (e.g. `60s`, `2m`, `1m30s`, `500ms`)"
        ))
    )]
    timeout: Option<Duration>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum NodeWaitCondition {
    Done,
    Exited,
}

impl From<NodeWaitCondition> for WaitTarget {
    fn from(value: NodeWaitCondition) -> Self {
        match value {
            NodeWaitCondition::Done => Self::Done,
            NodeWaitCondition::Exited => Self::Exited,
        }
    }
}

pub(super) fn run(args: WaitArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("node wait", wait_output::MODE)?;
    managed_wait::run(
        WaitRequest {
            server: args.target.server,
            expected_domain: Some(HostDomain::Node),
            target: args.until.into(),
            timeout: args.timeout,
            format,
        },
        ssh,
    )
}
