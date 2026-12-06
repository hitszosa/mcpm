//! Shared event-driven wait execution flow for managed lifecycle transitions.

use std::{path::PathBuf, time::Duration};

use anyhow::{Result, bail};
use kacco::{
    operations::shim::{FullStatusOutput, State},
    workspace::HostDomain,
};

use super::shim_support::{self, WaitOutcome, WaitTarget};
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    display::{server::control as display, workspace::format_exit},
    ssh::SshArgs,
};

/// Parameters for waiting until a managed instance reaches a target lifecycle state.
#[derive(Debug)]
pub(crate) struct WaitRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) target: WaitTarget,
    pub(crate) timeout: Option<Duration>,
}

/// Waits for `request.target` without modifying the managed instance.
pub(crate) fn run(request: WaitRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let runtime = Runtime::new()?;
    runtime.block_on(run_async(request, ssh))
}

async fn run_async(request: WaitRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    let target = request.target;
    let (executor, server, _) = shim_support::connect(ssh, request.server, "wait").await?;
    let status = shim_support::full_status(&executor, server, request.expected_domain).await?;
    let domain = status.domain();
    if target == WaitTarget::Rcon && domain == HostDomain::Node {
        bail!("RCON is not supported for Velocity Node workspaces; cannot wait for rcon");
    }
    let FullStatusOutput::Managed(full) = status else {
        if target == WaitTarget::Exited {
            display::write_wait_reached(target.label(), None, None)?;
            return Ok(CommandOutcome::Completed);
        }
        bail!("no managed run; launch the {} first", domain.short_name());
    };

    if target.matches(&full.snapshot.state) {
        display::write_wait_reached(
            target.label(),
            Some(&full.snapshot.reference.run_id),
            Some(&full.snapshot.state),
        )?;
        return Ok(CommandOutcome::Completed);
    }
    if let Some(reason) = shim_support::check_unreachable(target, domain, &full.snapshot.state) {
        bail!("{reason}");
    }
    if let State::Exited { reason } = &full.snapshot.state {
        bail!(
            "{} has already exited before reaching {}: {}",
            domain.short_name(),
            target.label(),
            format_exit(reason)
        );
    }

    match shim_support::wait_until(
        &executor,
        &full.snapshot.reference,
        Some(domain),
        target,
        request.timeout,
    )
    .await?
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
