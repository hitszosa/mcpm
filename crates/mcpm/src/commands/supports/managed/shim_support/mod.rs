//! Shared Host shim helpers for managed commands: connection, status waiting, log streaming, and control calls.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use kacco::{
    operations::{
        shim::{
            self, CommandInput, CommandPayload, CommandResult, CommandVisibility, ControlInput,
            FullStatus, FullStatusInput, FullStatusOutput, Inspect, InspectInput, Kill, KillResult,
            RconStatus, ShimRef, Snapshot, State, StatusInput, SubscribeStatus,
        },
        status::{Query as StatusQuery, StatusQueryInput, StatusQueryOutput},
    },
    workspace::HostDomain,
};
use kacco_exec::service::Executor;
use thiserror::Error;

use crate::{server::RemoteInfo, ssh::SshArgs};

pub(crate) mod logs;

/// Resolves the target Host executor and workspace argument for a managed command (including `@` cluster selectors).
pub(crate) async fn connect(
    ssh: SshArgs,
    server: PathBuf,
) -> Result<(Executor, PathBuf, Option<RemoteInfo>)> {
    let resolved = ssh.connect_workspace(server).await?;
    Ok((resolved.executor, resolved.path, resolved.remote))
}

/// Queries the current or terminal managed snapshot for a workspace directory.
pub(crate) async fn inspect(
    executor: &Executor,
    server: PathBuf,
    expected_domain: Option<HostDomain>,
) -> Result<Snapshot> {
    executor
        .call::<Inspect>(InspectInput {
            server: Some(server),
            run_id: None,
            expected_domain,
        })
        .await
}

/// Queries full managed status, distinguishing `NoManagedRun` from an active or exited run.
pub(crate) async fn full_status(
    executor: &Executor,
    server: PathBuf,
    expected_domain: Option<HostDomain>,
) -> Result<FullStatusOutput> {
    executor
        .call::<FullStatus>(FullStatusInput {
            server,
            expected_domain,
        })
        .await
}

/// Queries unified status, returning either single-instance status or a Velocity cluster topology graph.
pub(crate) async fn status_query(
    executor: &Executor,
    server: PathBuf,
    expected_domain: Option<HostDomain>,
    no_graph: bool,
) -> Result<StatusQueryOutput> {
    executor
        .call::<StatusQuery>(StatusQueryInput {
            server,
            expected_domain,
            no_graph,
        })
        .await
}

/// Sends one structured command payload (`Literal` or `GracefulStop`) to an active shim instance.
pub(crate) async fn send_command(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    listener_id: &str,
    command_id: String,
    payload: CommandPayload,
    visibility: CommandVisibility,
) -> Result<CommandResult> {
    send_command_with_channel(
        executor,
        reference,
        expected_domain,
        listener_id,
        command_id,
        payload,
        visibility,
        false,
    )
    .await
}

/// Sends one structured command payload to an active shim instance with optional strict RCON enforcement.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn send_command_with_channel(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    listener_id: &str,
    command_id: String,
    payload: CommandPayload,
    visibility: CommandVisibility,
    require_rcon: bool,
) -> Result<CommandResult> {
    executor
        .call::<shim::Command>(CommandInput {
            reference: reference.clone(),
            expected_domain,
            listener_id: listener_id.into(),
            command_id,
            payload,
            visibility,
            require_rcon,
        })
        .await
}

/// Requests immediate termination of Java or cancellation of a pending auto-restart.
pub(crate) async fn send_kill(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    listener_id: &str,
    command_id: String,
) -> Result<KillResult> {
    executor
        .call::<Kill>(ControlInput {
            reference: reference.clone(),
            expected_domain,
            listener_id: listener_id.into(),
            command_id,
        })
        .await
}

// region: wait_until

/// Target lifecycle condition observed over `SubscribeStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WaitTarget {
    Done,
    Rcon,
    Exited,
}

impl WaitTarget {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Rcon => "rcon",
            Self::Exited => "exited",
        }
    }

    pub(crate) fn matches(self, state: &State) -> bool {
        match self {
            Self::Done => state.is_done(),
            Self::Rcon => {
                matches!(state, State::Running { .. })
                    && state.rcon_status() == Some(RconStatus::Connected)
            }
            Self::Exited => state.is_exited(),
        }
    }
}

/// Outcome of an event-driven status wait.
pub(crate) enum WaitOutcome {
    Reached(Box<Snapshot>),
    Interrupted,
}

/// Returned when `wait_until` hits the caller-specified overall timeout.
#[derive(Debug, Error)]
#[error("timed out waiting for {subject} to reach {target} after {elapsed_secs:.1}s")]
pub(crate) struct WaitTimeout {
    pub(crate) subject: &'static str,
    pub(crate) target: &'static str,
    pub(crate) elapsed_secs: f64,
}

/// Subscribes to shim status updates without polling until `target` is reached, Java exits early,
/// RCON is permanently unavailable for the active generation, the overall timeout expires, or
/// Ctrl+C interrupts the local client.
pub(crate) async fn wait_until(
    executor: &Executor,
    reference: &ShimRef,
    expected_domain: Option<HostDomain>,
    target: WaitTarget,
    timeout: Option<Duration>,
) -> Result<WaitOutcome> {
    let started = Instant::now();
    let deadline = timeout.map(|limit| tokio::time::Instant::now() + limit);
    let subject = match expected_domain {
        Some(HostDomain::Node) => "node",
        _ => "server",
    };
    let status_input = StatusInput {
        reference: reference.clone(),
        expected_domain,
        interval_ms: None,
    };
    let heartbeat_timeout = status_input.timeout();
    let ctrl_c = tokio::signal::ctrl_c();
    tokio::pin!(ctrl_c);

    let mut channel = tokio::select! {
        signal = &mut ctrl_c => {
            signal.context("failed to listen for Ctrl+C")?;
            return Ok(WaitOutcome::Interrupted);
        }
        _ = sleep_until_optional(deadline), if deadline.is_some() => {
            return Err(WaitTimeout {
                subject,
                target: target.label(),
                elapsed_secs: started.elapsed().as_secs_f64(),
            }
            .into());
        }
        result = tokio::time::timeout(heartbeat_timeout, executor.call::<SubscribeStatus>(status_input)) => {
            result.context("state channel handshake timed out")??
        }
    };

    let mut observed_subject = subject;
    loop {
        let next_snapshot = tokio::select! {
            signal = &mut ctrl_c => {
                signal.context("failed to listen for Ctrl+C")?;
                return Ok(WaitOutcome::Interrupted);
            }
            _ = sleep_until_optional(deadline), if deadline.is_some() => {
                return Err(WaitTimeout {
                    subject: observed_subject,
                    target: target.label(),
                    elapsed_secs: started.elapsed().as_secs_f64(),
                }
                .into());
            }
            item = tokio::time::timeout(heartbeat_timeout, channel.next()) => {
                item.context("state channel heartbeat timed out; Java's state is not confirmed")?
            }
        };

        match next_snapshot {
            Some(snapshot) => {
                let snapshot = snapshot?;
                let domain = snapshot.domain();
                observed_subject = domain.short_name();
                match evaluate_wait_step(target, domain, &snapshot.state) {
                    WaitStep::Reached => return Ok(WaitOutcome::Reached(Box::new(snapshot))),
                    WaitStep::Unreachable(reason) => bail!("{reason}"),
                    WaitStep::ExitedEarly(reason) => {
                        bail!(
                            "{observed_subject} exited before reaching {}: {}",
                            target.label(),
                            crate::output::shared::workspace::format_exit(&reason)
                        );
                    }
                    WaitStep::Continue => {}
                }
            }
            None => {
                bail!(
                    "state channel disconnected before reaching {}",
                    target.label()
                );
            }
        }
    }
}

/// Evaluates whether `state` already satisfies `target` or proves `target` is unreachable.
pub(crate) fn check_unreachable(
    target: WaitTarget,
    domain: HostDomain,
    state: &State,
) -> Option<&'static str> {
    if target == WaitTarget::Rcon {
        if domain == HostDomain::Node {
            return Some(
                "RCON is not supported for Velocity Node workspaces; cannot wait for rcon",
            );
        }
        if matches!(state, State::Running { .. })
            && state.rcon_status() == Some(RconStatus::Unavailable)
        {
            return Some("RCON is unavailable for this server; cannot wait for rcon");
        }
    }
    None
}

#[derive(Debug, PartialEq, Eq)]
enum WaitStep {
    Reached,
    Unreachable(&'static str),
    ExitedEarly(shim::ExitReason),
    Continue,
}

fn evaluate_wait_step(target: WaitTarget, domain: HostDomain, state: &State) -> WaitStep {
    if let Some(reason) = check_unreachable(target, domain, state) {
        return WaitStep::Unreachable(reason);
    }
    if target.matches(state) {
        return WaitStep::Reached;
    }
    if let State::Exited { reason } = state {
        return WaitStep::ExitedEarly(reason.clone());
    }
    WaitStep::Continue
}

async fn sleep_until_optional(deadline: Option<tokio::time::Instant>) {
    if let Some(deadline) = deadline {
        tokio::time::sleep_until(deadline).await;
    }
}

// endregion

/// Parses a positive CLI duration such as `30`, `30s`, `500ms`, `2m`, `1m30s`, or `1h`.
pub(crate) fn parse_duration(raw: &str) -> Result<Duration> {
    let trimmed = raw.trim();
    ensure!(
        !trimmed.is_empty(),
        "duration must not be empty (examples: 30s, 2m, 1m30s, 500ms)"
    );
    if trimmed.bytes().all(|byte| byte.is_ascii_digit()) {
        let secs: u64 = trimmed
            .parse()
            .with_context(|| format!("invalid duration {raw:?}"))?;
        ensure!(secs > 0, "duration must be greater than zero");
        return Ok(Duration::from_secs(secs));
    }

    let bytes = trimmed.as_bytes();
    let mut index = 0;
    let mut total_ms: u128 = 0;
    while index < bytes.len() {
        let num_start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        ensure!(
            index > num_start,
            "invalid duration {raw:?}; expected positive segments like 30s, 2m, 1m30s, 500ms"
        );
        let value: u128 = trimmed[num_start..index]
            .parse()
            .with_context(|| format!("invalid duration number in {raw:?}"))?;
        let unit_start = index;
        while index < bytes.len() && bytes[index].is_ascii_alphabetic() {
            index += 1;
        }
        let unit = &trimmed[unit_start..index];
        let multiplier: u128 = match unit {
            "ms" => 1,
            "s" => 1_000,
            "m" => 60_000,
            "h" => 3_600_000,
            _ => bail!("unknown duration unit {unit:?} in {raw:?}; expected ms, s, m, or h"),
        };
        let segment = value
            .checked_mul(multiplier)
            .context("duration value overflow")?;
        total_ms = total_ms
            .checked_add(segment)
            .context("duration value overflow")?;
    }
    ensure!(total_ms > 0, "duration must be greater than zero");
    let total_ms = u64::try_from(total_ms).context("duration exceeds supported range")?;
    Ok(Duration::from_millis(total_ms))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_seconds_and_compound_durations_and_rejects_zero_or_invalid() {
        assert_eq!(parse_duration("30").unwrap(), Duration::from_secs(30));
        assert_eq!(parse_duration("500ms").unwrap(), Duration::from_millis(500));
        assert_eq!(parse_duration("1m30s").unwrap(), Duration::from_secs(90));
        assert_eq!(
            parse_duration("1h2m3s4ms").unwrap(),
            Duration::from_millis(3_723_004)
        );
        for invalid in ["", "0", "0s", "-5s", "10d", "s", "10s5"] {
            assert!(
                parse_duration(invalid).is_err(),
                "expected error for {invalid:?}"
            );
        }
    }
}
