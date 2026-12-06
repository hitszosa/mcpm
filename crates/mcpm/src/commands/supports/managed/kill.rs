//! Shared force-kill and auto-restart cancellation execution flow.

use std::path::PathBuf;

use anyhow::Result;
use kacco::{
    operations::shim::{ExitReason, FullStatusOutput, KillResult, State},
    workspace::HostDomain,
};

use super::shim_support::{self, WaitOutcome, WaitTarget};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::server::control as display,
    ssh::SshArgs,
};

/// Parameters for force-killing a managed Java process or cancelling auto-restart.
#[derive(Debug)]
pub(crate) struct KillRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) no_wait: bool,
}

/// Dispatches force-kill and waits until Java exits unless `no_wait` is set.
pub(crate) fn run(request: KillRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(request, ssh))
}

async fn run_async(request: KillRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let (executor, server, _) = shim_support::connect(ssh, request.server, "kill").await?;
    let status = shim_support::full_status(&executor, server, request.expected_domain).await?;
    let domain = status.domain();
    let FullStatusOutput::Managed(full) = status else {
        display::write_already_stopped(domain, "already_exited", None, None)?;
        return Ok(CommandOutcome::Completed);
    };
    let reference = full.snapshot.reference;
    if let State::Exited { reason } = &full.snapshot.state {
        display::write_already_stopped(
            domain,
            "already_exited",
            Some(&reference.run_id),
            Some(reason),
        )?;
        return Ok(CommandOutcome::Completed);
    }

    let listener_id = uuid::Uuid::new_v4().to_string();
    let result = shim_support::send_kill(
        &executor,
        &reference,
        Some(domain),
        &listener_id,
        uuid::Uuid::new_v4().to_string(),
    )
    .await?;
    if result == KillResult::AlreadyExited {
        let final_snap =
            shim_support::inspect(&executor, reference.server.clone(), Some(domain)).await?;
        if let Some(reason) = final_snap.state.exit_reason() {
            display::write_already_stopped(
                domain,
                "already_exited",
                Some(&final_snap.reference.run_id),
                Some(reason),
            )?;
            return Ok(CommandOutcome::Completed);
        }
        // Still draining pipes / publishing finished.json; continue waiting unless --no-wait.
    }

    if request.no_wait {
        display::write_dispatched("kill_sent", "killing", "Kill sent", &reference.run_id)?;
        return Ok(CommandOutcome::Completed);
    }

    let final_snap = match shim_support::wait_until(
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
    };
    let reason = final_snap
        .state
        .exit_reason()
        .cloned()
        .unwrap_or(ExitReason::Exited);
    display::write_exited("killed", &reference.run_id, &reason)?;
    Ok(CommandOutcome::Completed)
}
