//! Event-driven read-only wait for a managed server to reach a target lifecycle state.

use std::{path::PathBuf, time::Duration};

use anyhow::{Result, bail};
use clap::{Args, ValueEnum, builder::StyledStr};
use mcpm_backend::operations::server::shim::{FullStatusOutput, State};
use mcpm_rich::rich;

use super::shim_support::{self, WaitOutcome, WaitTarget};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::server::{control as display, format_exit},
    help::{self, Help},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Read-only: waits for server state transitions without changing the server.
            - Waiting for [done](primary) or [rcon](primary) fails immediately if there is no managed run or if Java exits before reaching the target state.
            - Waiting for [rcon](primary) fails immediately when RCON is unavailable for the running server.
            - Waiting for [exited](primary) succeeds immediately if Java has already exited or no managed run is active.
            - `Ctrl+C` cancels waiting with exit code `130` without affecting the server.
            "
        ),
    );
    help.section(
        "Examples",
        &rich!(
            "
            `mcpm wait -u done --timeout 2m`

            `mcpm wait -u exited -s ./server`
            "
        ),
    );
    help.section(
        "Modes",
        &rich!(
            "
            - [Console](primary): concise status line once the target state is reached.
            - [Raw](primary) (`--raw` or redirected stdout): tab-separated `reached\\t<target>\\t<run_id>\\t<detail>`.
            "
        ),
    );
    help.finish()
}

#[derive(Debug, Args)]
#[command(after_help = after_help())]
pub(super) struct WaitArgs {
    /// Registered server directory or Remote workspace; defaults to the current directory.
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    server: PathBuf,
    /// Target server state to wait for.
    #[arg(short = 'u', long, value_enum, value_name = "STATE")]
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
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(args, ssh))
}

async fn run_async(args: WaitArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let target: WaitTarget = args.until.into();
    let (executor, server, _) = shim_support::connect(ssh, args.server, "wait").await?;
    let status = shim_support::full_status(&executor, server).await?;
    let FullStatusOutput::Managed(full) = status else {
        if target == WaitTarget::Exited {
            display::write_wait_reached(target.label(), None, None)?;
            return Ok(CommandOutcome::Completed);
        }
        bail!("no managed run; launch the server first");
    };

    if target.matches(&full.snapshot.state) {
        display::write_wait_reached(
            target.label(),
            Some(&full.snapshot.reference.run_id),
            Some(&full.snapshot.state),
        )?;
        return Ok(CommandOutcome::Completed);
    }
    if let Some(reason) = shim_support::check_unreachable(target, &full.snapshot.state) {
        bail!("{reason}");
    }
    if let State::Exited { reason } = &full.snapshot.state {
        bail!(
            "server has already exited before reaching {}: {}",
            target.label(),
            format_exit(reason)
        );
    }

    match shim_support::wait_until(&executor, &full.snapshot.reference, target, args.timeout).await?
    {
        WaitOutcome::Reached(snap) => {
            display::write_wait_reached(
                target.label(),
                Some(&snap.reference.run_id),
                Some(&snap.state),
            )?;
            Ok(CommandOutcome::Completed)
        }
        WaitOutcome::Interrupted => Ok(CommandOutcome::Exited(130)),
    }
}
