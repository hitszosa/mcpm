//! Shared force-kill and auto-restart cancellation execution flow.

use std::{
    io::{self, Write},
    path::PathBuf,
};

use anyhow::{Context, Result};
use kacco::{
    operations::shim::{ExitReason, FullStatusOutput, KillResult, State},
    workspace::HostDomain,
};

use super::shim_support::{self, WaitOutcome, WaitTarget};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    output::{
        self, OutputFormat,
        shared::managed::kill::{self as kill_contract, KillOutcome},
    },
    ssh::SshArgs,
};

/// Parameters for force-killing a managed Java process or cancelling auto-restart.
#[derive(Debug)]
pub(crate) struct KillRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) no_wait: bool,
    pub(crate) format: OutputFormat,
}

/// Dispatches force-kill and waits until Java exits unless `no_wait` is set.
pub(crate) fn run(request: KillRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(request, ssh))
}

async fn run_async(request: KillRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let format = request.format;
    let (executor, server, _) = shim_support::connect(ssh, request.server).await?;
    let status = shim_support::full_status(&executor, server, request.expected_domain).await?;
    let domain = status.domain();
    let FullStatusOutput::Managed(full) = status else {
        let server = match status {
            FullStatusOutput::NoManagedRun { server, .. } => server,
            FullStatusOutput::Managed(_) => unreachable!(),
        };
        render_output(
            &kill_contract::Output {
                domain,
                server: &server,
                outcome: KillOutcome::AlreadyExited {
                    run_id: None,
                    reason: None,
                },
            },
            format,
        )?;
        return Ok(CommandOutcome::Completed);
    };
    let reference = full.snapshot.reference;
    if let State::Exited { reason } = &full.snapshot.state {
        render_output(
            &kill_contract::Output {
                domain,
                server: &reference.server,
                outcome: KillOutcome::AlreadyExited {
                    run_id: Some(&reference.run_id),
                    reason: Some(reason),
                },
            },
            format,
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
            render_output(
                &kill_contract::Output {
                    domain,
                    server: &final_snap.reference.server,
                    outcome: KillOutcome::AlreadyExited {
                        run_id: Some(&final_snap.reference.run_id),
                        reason: Some(reason),
                    },
                },
                format,
            )?;
            return Ok(CommandOutcome::Completed);
        }
        // Still draining pipes / publishing finished.json; continue waiting unless --no-wait.
    }

    if request.no_wait {
        render_output(
            &kill_contract::Output {
                domain,
                server: &reference.server,
                outcome: KillOutcome::Dispatched {
                    run_id: &reference.run_id,
                },
            },
            format,
        )?;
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
    render_output(
        &kill_contract::Output {
            domain,
            server: &reference.server,
            outcome: KillOutcome::Killed {
                run_id: &reference.run_id,
                reason: &reason,
            },
        },
        format,
    )?;
    Ok(CommandOutcome::Completed)
}

fn render_output(out: &kill_contract::Output<'_>, format: OutputFormat) -> Result<()> {
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, out, format)
        .context("failed to write kill output")?;
    stdout.flush().context("failed to flush kill output")?;
    Ok(())
}
