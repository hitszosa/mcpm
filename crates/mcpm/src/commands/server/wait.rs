//! Auto-routed event-driven read-only wait CLI adapter delegating to `supports::managed::wait`.

use std::time::Duration;

use anyhow::Result;
use clap::{Args, ValueEnum, builder::StyledStr};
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
    help::{self, Help, SERVER_ONLY_TAG},
    output::{self, server::wait as wait_output},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let node = &crate::program::roots().node;
    let mut help = Help::new();
    help.section(
        "Workspace Routing",
        &rich!(
            "
            - Automatically targets either a [Minecraft Server](primary) or a [Velocity Node](primary) according to the host workspace manifest.
            - `-u rcon` [{SERVER_ONLY_TAG}](warning) is rejected on Velocity Node workspaces.
            - Use `{node} wait --help` to see only Velocity-compatible states.
            "
        ),
    );
    help.section(
        "Behavior",
        &rich!(
            "
            - Read-only: waits for lifecycle transitions without changing the target process.
            - Waiting for [done](primary) or [rcon](primary) fails immediately if there is no managed run or if Java exits before reaching the target state.
            - Waiting for [rcon](primary) [{SERVER_ONLY_TAG}](warning) fails immediately when RCON is unavailable.
            - Waiting for [exited](primary) succeeds immediately if Java has already exited or no managed run is active.
            - `Ctrl+C` cancels waiting with exit code `130` without affecting the target.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `mcpm wait -u done --timeout 2m`

            `mcpm wait ./server -u exited`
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
    #[arg(
        short = 'u',
        long,
        value_enum,
        value_name = "STATE",
        help = help::inline(&rich!(
            "Target state to wait for: `done`, `exited`, or `rcon` [{SERVER_ONLY_TAG}](warning)"
        ))
    )]
    until: WaitCondition,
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
enum WaitCondition {
    Done,
    Rcon,
    Exited,
}

impl From<WaitCondition> for WaitTarget {
    fn from(value: WaitCondition) -> Self {
        match value {
            WaitCondition::Done => Self::Done,
            WaitCondition::Rcon => Self::Rcon,
            WaitCondition::Exited => Self::Exited,
        }
    }
}

pub(super) fn run(args: WaitArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = output::resolve("wait", wait_output::MODE)?;
    managed_wait::run(
        WaitRequest {
            server: args.target.server,
            expected_domain: None,
            target: args.until.into(),
            timeout: args.timeout,
            format,
        },
        ssh,
    )
}
