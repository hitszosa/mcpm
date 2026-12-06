//! Shared graceful stop and auto-restart cancellation execution flow.

use std::{path::PathBuf, time::Duration};

use anyhow::{Context, Result};
use kacco::{
    operations::shim::{
        CommandPayload, CommandStatus, CommandVisibility, ExitReason, FullStatusOutput, KillResult,
        State,
    },
    workspace::HostDomain,
};

use super::shim_support::{self, WaitOutcome, WaitTarget, WaitTimeout};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::server::control as display,
    ssh::SshArgs,
};

/// Parameters for gracefully stopping a managed instance or cancelling auto-restart.
#[derive(Debug)]
pub(crate) struct StopRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) no_wait: bool,
    pub(crate) timeout: Option<Duration>,
    pub(crate) kill_on_timeout: bool,
}

/// Dispatches graceful stop (or restart cancellation), waits for exit unless `no_wait`, and
/// optionally escalates to kill on timeout.
pub(crate) fn run(request: StopRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(request, ssh))
}

async fn run_async(request: StopRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let (executor, server, _) = shim_support::connect(ssh, request.server, "stop").await?;
    let status = shim_support::full_status(&executor, server, request.expected_domain).await?;
    let domain = status.domain();
    let FullStatusOutput::Managed(full) = status else {
        display::write_already_stopped(domain, "already_stopped", None, None)?;
        return Ok(CommandOutcome::Completed);
    };
    let reference = full.snapshot.reference;
    if let State::Exited { reason } = &full.snapshot.state {
        display::write_already_stopped(
            domain,
            "already_stopped",
            Some(&reference.run_id),
            Some(reason),
        )?;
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
            Some(domain),
            &listener_id,
            uuid::Uuid::new_v4().to_string(),
            CommandPayload::GracefulStop,
            CommandVisibility::User,
        )
        .await?;
        if result.status == CommandStatus::Exited {
            let final_snap =
                shim_support::inspect(&executor, reference.server.clone(), Some(domain)).await?;
            if let Some(reason) = final_snap.state.exit_reason() {
                display::write_already_stopped(
                    domain,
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

    if request.no_wait {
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
        Some(domain),
        WaitTarget::Exited,
        request.timeout,
    )
    .await
    {
        Ok(WaitOutcome::Reached(snap)) => *snap,
        Ok(WaitOutcome::Interrupted) => return Ok(CommandOutcome::Exited(130)),
        Err(error) if request.kill_on_timeout && error.is::<WaitTimeout>() => {
            let elapsed = error
                .downcast_ref::<WaitTimeout>()
                .map_or(0.0, |timeout| timeout.elapsed_secs);
            display::write_escalating_kill(elapsed)?;
            let kill_result = shim_support::send_kill(
                &executor,
                &reference,
                Some(domain),
                &listener_id,
                uuid::Uuid::new_v4().to_string(),
            )
            .await
            .context("failed to escalate stop timeout to kill")?;
            escalated = kill_result == KillResult::Accepted;
            match shim_support::wait_until(
                &executor,
                &reference,
                Some(domain),
                WaitTarget::Exited,
                None,
            )
            .await?
            {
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
