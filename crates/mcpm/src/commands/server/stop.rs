//! Graceful server stop and auto-restart cancellation without entering attach.

use std::{path::PathBuf, time::Duration};

use anyhow::{Context, Result};
use clap::{Args, builder::StyledStr};
use mcpm_backend::operations::server::shim::{
    CommandStatus, CommandVisibility, ExitReason, FullStatusOutput, KillResult, State,
};
use mcpm_rich::rich;

use super::shim_support::{self, WaitOutcome, WaitTarget, WaitTimeout};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::server::control as display,
    help::{self, Help},
    ssh::SshArgs,
};

fn after_help() -> StyledStr {
    let mut help = Help::new();
    help.section(
        "Behavior",
        &rich!(
            "
            - Sends `stop` to a running server, or cancels a pending auto-restart.
            - Waits until Java exits by default; pass `-W`/`--no-wait` to return immediately after dispatch.
            - Idempotent: exits `0` if the server is already stopped or has no managed run.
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
    /// Registered server directory or Remote workspace; defaults to the current directory.
    #[arg(short = 's', long, value_name = "PATH", default_value = ".")]
    server: PathBuf,
    #[arg(
        short = 'W',
        long,
        conflicts_with_all = ["timeout", "kill_on_timeout"],
        help = help::inline(&rich!(
            "Return after dispatching `stop` without waiting for Java to exit"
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
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(args, ssh))
}

async fn run_async(args: StopArgs, ssh: SshArgs) -> Result<CommandOutcome> {
    let (executor, server, _) = shim_support::connect(ssh, args.server, "stop").await?;
    let status = shim_support::full_status(&executor, server).await?;
    let FullStatusOutput::Managed(full) = status else {
        display::write_already_stopped("already_stopped", None, None)?;
        return Ok(CommandOutcome::Completed);
    };
    let reference = full.snapshot.reference;
    if let State::Exited { reason } = &full.snapshot.state {
        display::write_already_stopped("already_stopped", Some(&reference.run_id), Some(reason))?;
        return Ok(CommandOutcome::Completed);
    }

    let listener_id = uuid::Uuid::new_v4().to_string();
    let mut cancelled_restart = false;
    if matches!(
        full.snapshot.state,
        State::Running { .. } | State::Restarting { .. }
    ) {
        let was_restarting = matches!(full.snapshot.state, State::Restarting { .. });
        let result = shim_support::send_command(
            &executor,
            &reference,
            &listener_id,
            uuid::Uuid::new_v4().to_string(),
            "stop".into(),
            CommandVisibility::User,
        )
        .await?;
        if result.status == CommandStatus::Exited {
            let final_snap = shim_support::inspect(&executor, reference.server.clone()).await?;
            if let Some(reason) = final_snap.state.exit_reason() {
                display::write_already_stopped(
                    "already_stopped",
                    Some(&final_snap.reference.run_id),
                    Some(reason),
                )?;
                return Ok(CommandOutcome::Completed);
            }
            // Otherwise the shim is still draining pipes/writing finished.json; fall through to
            // wait (or return immediately if --no-wait) so running.lock is released before exit 0.
        } else {
            cancelled_restart = was_restarting;
        }
    }

    if args.no_wait {
        if cancelled_restart {
            display::write_dispatched(
                "cancelled_restart",
                "exiting",
                "Cancelled auto-restart",
                &reference.run_id,
            )?;
        } else {
            display::write_dispatched("stop_sent", "stopping", "Stop sent", &reference.run_id)?;
        }
        return Ok(CommandOutcome::Completed);
    }

    let mut escalated = false;
    let final_snap = match shim_support::wait_until(
        &executor,
        &reference,
        WaitTarget::Exited,
        args.timeout,
    )
    .await
    {
        Ok(WaitOutcome::Reached(snap)) => *snap,
        Ok(WaitOutcome::Interrupted) => return Ok(CommandOutcome::Exited(130)),
        Err(error) if args.kill_on_timeout && error.is::<WaitTimeout>() => {
            let elapsed = error
                .downcast_ref::<WaitTimeout>()
                .map_or(0.0, |timeout| timeout.elapsed_secs);
            display::write_escalating_kill(elapsed)?;
            let kill_result = shim_support::send_kill(
                &executor,
                &reference,
                &listener_id,
                uuid::Uuid::new_v4().to_string(),
            )
            .await
            .context("failed to escalate stop timeout to kill")?;
            escalated = kill_result == KillResult::Accepted;
            match shim_support::wait_until(&executor, &reference, WaitTarget::Exited, None).await? {
                WaitOutcome::Reached(snap) => *snap,
                WaitOutcome::Interrupted => return Ok(CommandOutcome::Exited(130)),
            }
        }
        Err(error) => return Err(error),
    };

    let reason = final_snap
        .state
        .exit_reason()
        .cloned()
        .unwrap_or(ExitReason::Exited);
    let action = if escalated {
        "killed"
    } else if cancelled_restart {
        "cancelled_restart"
    } else {
        "stopped"
    };
    display::write_exited(action, &reference.run_id, &reason)?;
    Ok(CommandOutcome::Completed)
}
