//! Shared streaming graceful stop frontend delegating execution to Host `shim.stop`.

use std::{
    io::{self, Write},
    path::PathBuf,
    time::Duration,
};

use anyhow::{Context, Result};
use clap::ValueEnum;
use kacco::{
    operations::shim::{Stop, StopEvent, StopInput, StopWaitMode},
    workspace::HostDomain,
};

use super::shim_support;
use crate::{
    commands::{CommandOutcome, execution::Runtime},
    output::{
        self, OutputFormat, UsageError,
        shared::managed::stop::{self as stop_contract, StopProgress},
    },
    ssh::SshArgs,
};

/// CLI wait mode shared by `mcpm stop` and `mcpm node stop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum StopWaitArg {
    /// Wait for the Velocity node and all cascaded cluster subnodes stopped by `onStop` policies.
    All,
    /// Wait only for the target workspace's own Java process to exit.
    #[value(name = "self")]
    SelfOnly,
    /// Return immediately after dispatching graceful stop without waiting for Java to exit.
    None,
}

impl From<StopWaitArg> for StopWaitMode {
    fn from(value: StopWaitArg) -> Self {
        match value {
            StopWaitArg::All => Self::All,
            StopWaitArg::SelfOnly => Self::SelfOnly,
            StopWaitArg::None => Self::None,
        }
    }
}

/// Parameters for gracefully stopping a managed instance or cancelling auto-restart.
#[derive(Debug)]
pub(crate) struct StopRequest {
    pub(crate) server: PathBuf,
    pub(crate) expected_domain: Option<HostDomain>,
    pub(crate) wait: Option<StopWaitMode>,
    pub(crate) timeout: Option<Duration>,
    pub(crate) kill_on_timeout: bool,
    pub(crate) format: OutputFormat,
}

/// Streams `shim.stop` from the owning Host, rendering live waiting targets on stderr and
/// detaching cleanly (`130`) on `Ctrl+C` without force-killing active processes.
pub(crate) fn run(request: StopRequest, ssh: SshArgs) -> Result<CommandOutcome> {
    if request.wait == Some(StopWaitMode::None)
        && (request.timeout.is_some() || request.kill_on_timeout)
    {
        return Err(UsageError::InvalidArgument(
            "--timeout and --kill-on-timeout cannot be combined with `--wait none` or `--no-wait`"
                .to_owned(),
        )
        .into());
    }
    let timeout_ms = request
        .timeout
        .map(|duration| {
            u64::try_from(duration.as_millis())
                .context("timeout duration exceeds supported range")
                .map(|ms| ms.max(1))
        })
        .transpose()?;

    let runtime = Runtime::new()?;
    runtime.block_on(run_async(request, timeout_ms, ssh))
}

async fn run_async(
    request: StopRequest,
    timeout_ms: Option<u64>,
    ssh: SshArgs,
) -> Result<CommandOutcome> {
    let format = request.format;
    let cascade_requested = request.wait != Some(StopWaitMode::SelfOnly)
        && request.wait != Some(StopWaitMode::None);
    let (executor, server, _) = shim_support::connect(ssh, request.server).await?;
    let mut events = executor
        .call::<Stop>(StopInput {
            server,
            expected_domain: request.expected_domain,
            wait: request.wait,
            timeout_ms,
            kill_on_timeout: request.kill_on_timeout,
        })
        .await?;

    let mut progress = StopProgress::default();
    let mut outcome = None;
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);

    loop {
        tokio::select! {
            biased;
            signal = &mut ctrl_c => {
                signal.context("failed to listen for Ctrl+C")?;
                drop(progress);
                drop(events);
                stop_contract::write_stop_wait_detached()?;
                return Ok(CommandOutcome::Exited(130));
            }
            item = events.next() => match item {
                Some(Ok(StopEvent::Waiting { target })) => {
                    progress.waiting(&target);
                }
                Some(Ok(StopEvent::TargetExited { path, run_id, .. })) => {
                    progress.target_exited(&path, &run_id);
                }
                Some(Ok(StopEvent::EscalatingKill {
                    elapsed_secs,
                    root_timed_out,
                    targets,
                })) => {
                    let cascade_skipped = root_timed_out
                        && cascade_requested
                        && targets
                            .first()
                            .is_some_and(|target| target.domain == HostDomain::Node);
                    progress.escalating_kill(
                        elapsed_secs,
                        root_timed_out,
                        &targets,
                        cascade_skipped,
                    )?;
                }
                Some(Ok(StopEvent::Finished { outcome: final_outcome })) => {
                    outcome = Some(final_outcome);
                }
                Some(Err(error)) => {
                    drop(progress);
                    return Err(error);
                }
                None => break,
            }
        }
    }

    drop(progress);
    let outcome = outcome.context("stop stream ended without a terminal outcome")?;
    let out = stop_contract::Output { outcome: &outcome };
    let mut stdout = io::stdout().lock();
    output::render_console_json(&mut stdout, &out, format)
        .context("failed to write stop output")?;
    stdout.flush().context("failed to flush stop output")?;
    Ok(CommandOutcome::Completed)
}
