//! Host streaming graceful stop operation (`shim.stop`) unifying single-instance and cascading
//! Velocity cluster shutdown waiting, live target notifications, and timeout escalation.

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use kacco_exec::operation::{Operation, StreamSender, StreamingOutput};
use serde::{Deserialize, Serialize};

use super::{
    CommandInput, CommandPayload, CommandResult, CommandStatus, CommandVisibility, ControlInput,
    ExitReason, FullStatusInput, FullStatusOutput, InspectInput, KillResult, ShimRef, Snapshot,
    State, StatusInput,
};
use crate::{
    cluster::stop::{
        ClusterStopWait, describe_active_state, format_target, wait_cluster_subnodes,
    },
    config::ShimConfig,
    shim::{self, Request, StatusSubscription},
    workspace::HostDomain,
};

/// Host streaming graceful stop operation (`shim.stop`).
pub struct Stop;

impl Operation for Stop {
    const ID: &'static str = "shim.stop";
    type Input = StopInput;
    type Output = StreamingOutput<StopEvent>;

    async fn run(input: Self::Input) -> Result<Self::Output> {
        let shim_config = crate::config::current().shim;
        Ok(StreamingOutput::new(move |sender| async move {
            run_stop(input, shim_config, &sender).await
        }))
    }
}

/// Wait policy for `shim.stop`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopWaitMode {
    /// Wait for the Velocity Node and all cascading cluster subnodes stopped by `onStop` policies.
    All,
    /// Wait only for the target workspace's own Java process to exit.
    #[serde(rename = "self")]
    SelfOnly,
    /// Return immediately after dispatching graceful stop (or cancelling auto-restart).
    None,
}

/// Request payload for `shim.stop`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopInput {
    pub server: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_domain: Option<HostDomain>,
    /// Explicit wait mode; `None` selects domain default (`All` for Node, `SelfOnly` for Server).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<StopWaitMode>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub kill_on_timeout: bool,
}

/// One managed workspace instance tracked during `shim.stop` waiting or timeout escalation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StopTarget {
    pub path: PathBuf,
    pub run_id: String,
    pub domain: HostDomain,
    /// Cluster route selector relative to the stopped root node (e.g. `"@lobby"`, `"@minigames/bed"`),
    /// or `None` for the root target itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
}

/// Streaming progress and completion events emitted by `shim.stop`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StopEvent {
    /// Started waiting for an active target instance to reach `Exited`.
    Waiting { target: StopTarget },
    /// A previously announced waiting target has reached `Exited`.
    TargetExited {
        path: PathBuf,
        run_id: String,
        reason: ExitReason,
    },
    /// `--timeout` expired with `--kill-on-timeout`; escalating remaining active targets to force-kill.
    EscalatingKill {
        elapsed_secs: f64,
        /// `true` when the root target itself timed out before exiting.
        root_timed_out: bool,
        targets: Vec<StopTarget>,
    },
    /// Terminal outcome of `shim.stop`.
    Finished { outcome: StopOutcome },
}

/// Terminal summary of a completed `shim.stop` operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum StopOutcome {
    /// Target was already stopped (and, in `All` mode, no cascaded subnodes remained active).
    AlreadyStopped {
        domain: HostDomain,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<ExitReason>,
    },
    /// Graceful stop (or auto-restart cancellation) was dispatched with `StopWaitMode::None`.
    Dispatched {
        domain: HostDomain,
        run_id: String,
        cancelled_restart: bool,
    },
    /// Target (and any waited cluster subnodes) reached `Exited`.
    Exited {
        domain: HostDomain,
        run_id: String,
        reason: ExitReason,
        cancelled_restart: bool,
        /// `true` when the root target itself was force-killed via `--kill-on-timeout`.
        root_killed_on_timeout: bool,
        /// Total cascaded subnodes observed/waited to exit in `All` mode.
        #[serde(default)]
        subnodes_stopped: usize,
        /// Cascaded subnodes that timed out and were force-killed via `--kill-on-timeout`.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        killed_subnodes: Vec<StopTarget>,
    },
}

async fn run_stop(
    input: StopInput,
    shim_config: ShimConfig,
    sender: &StreamSender<StopEvent>,
) -> Result<()> {
    let server =
        std::fs::canonicalize(&input.server).context("failed to resolve workspace root")?;
    let domain = crate::workspace::resolve_host_domain(&server, input.expected_domain)?;
    crate::workspace::require_current_for_domain(&server, domain)?;

    if domain == HostDomain::Server && input.wait == Some(StopWaitMode::All) {
        bail!(
            "--wait all is only supported for Velocity Node workspaces, not Minecraft Server workspaces"
        );
    }

    let wait_mode = input.wait.unwrap_or(match domain {
        HostDomain::Node => StopWaitMode::All,
        HostDomain::Server => StopWaitMode::SelfOnly,
    });

    if wait_mode == StopWaitMode::None {
        ensure!(
            input.timeout_ms.is_none() && !input.kill_on_timeout,
            "--timeout and --kill-on-timeout cannot be combined with non-waiting stop (`--wait none` / `--no-wait`)"
        );
    }
    if input.kill_on_timeout {
        ensure!(
            input.timeout_ms.is_some(),
            "--kill-on-timeout requires --timeout"
        );
    }
    let timeout = match input.timeout_ms {
        Some(0) => bail!("timeout duration must be greater than zero"),
        Some(ms) => Some(Duration::from_millis(ms)),
        None => None,
    };

    let started = Instant::now();
    let deadline = timeout.map(|limit| tokio::time::Instant::now() + limit);

    let status = shim::full_status(FullStatusInput {
        server: server.clone(),
        expected_domain: Some(domain),
    })
    .await?;
    let FullStatusOutput::Managed(full) = status else {
        sender
            .send(StopEvent::Finished {
                outcome: StopOutcome::AlreadyStopped {
                    domain,
                    run_id: None,
                    reason: None,
                },
            })
            .await?;
        return Ok(());
    };

    let reference = full.snapshot.reference;
    if full.snapshot.state.is_exited() && full.live.is_none() {
        let reason = full
            .snapshot
            .state
            .exit_reason()
            .cloned()
            .unwrap_or(ExitReason::Exited);
        if domain == HostDomain::Node && wait_mode == StopWaitMode::All {
            let summary = wait_cluster_subnodes(ClusterStopWait {
                root_path: &reference.server,
                root_run_id: &reference.run_id,
                started,
                deadline,
                kill_on_timeout: input.kill_on_timeout,
                shim_config,
                sender,
            })
            .await?;
            if summary.waited_any_active || !summary.killed_subnodes.is_empty() {
                sender
                    .send(StopEvent::Finished {
                        outcome: StopOutcome::Exited {
                            domain,
                            run_id: reference.run_id,
                            reason,
                            cancelled_restart: false,
                            root_killed_on_timeout: false,
                            subnodes_stopped: summary.subnodes_stopped,
                            killed_subnodes: summary.killed_subnodes,
                        },
                    })
                    .await?;
                return Ok(());
            }
        }
        sender
            .send(StopEvent::Finished {
                outcome: StopOutcome::AlreadyStopped {
                    domain,
                    run_id: Some(reference.run_id),
                    reason: Some(reason),
                },
            })
            .await?;
        return Ok(());
    }

    let listener_id = uuid::Uuid::new_v4().to_string();
    let mut cancelled_restart = false;
    if matches!(
        full.snapshot.state,
        State::Running { .. } | State::Restarting { .. }
    ) {
        let was_restarting = matches!(full.snapshot.state, State::Restarting { .. });
        let (result, _) = shim::call::<CommandResult>(Request::Command(CommandInput {
            reference: reference.clone(),
            expected_domain: Some(domain),
            listener_id: listener_id.clone(),
            visibility: CommandVisibility::User,
            command_id: uuid::Uuid::new_v4().to_string(),
            payload: CommandPayload::GracefulStop,
            require_rcon: false,
        }))
        .await?;
        if result.status == CommandStatus::Exited {
            let (final_snap, _) = shim::call::<Snapshot>(Request::Inspect(InspectInput {
                server: Some(reference.server.clone()),
                run_id: None,
                expected_domain: Some(domain),
            }))
            .await?;
            if let Some(reason) = final_snap.state.exit_reason() {
                if domain == HostDomain::Node && wait_mode == StopWaitMode::All {
                    let summary = wait_cluster_subnodes(ClusterStopWait {
                        root_path: &reference.server,
                        root_run_id: &final_snap.reference.run_id,
                        started,
                        deadline,
                        kill_on_timeout: input.kill_on_timeout,
                        shim_config,
                        sender,
                    })
                    .await?;
                    if summary.waited_any_active || !summary.killed_subnodes.is_empty() {
                        sender
                            .send(StopEvent::Finished {
                                outcome: StopOutcome::Exited {
                                    domain,
                                    run_id: final_snap.reference.run_id,
                                    reason: reason.clone(),
                                    cancelled_restart: false,
                                    root_killed_on_timeout: false,
                                    subnodes_stopped: summary.subnodes_stopped,
                                    killed_subnodes: summary.killed_subnodes,
                                },
                            })
                            .await?;
                        return Ok(());
                    }
                }
                sender
                    .send(StopEvent::Finished {
                        outcome: StopOutcome::AlreadyStopped {
                            domain,
                            run_id: Some(final_snap.reference.run_id),
                            reason: Some(reason.clone()),
                        },
                    })
                    .await?;
                return Ok(());
            }
            // Otherwise the shim is still draining pipes/writing finished.json; fall through to
            // wait (or return immediately if `--wait none`) so running.lock is released before exit 0.
        } else {
            cancelled_restart = was_restarting;
        }
    }

    if wait_mode == StopWaitMode::None {
        sender
            .send(StopEvent::Finished {
                outcome: StopOutcome::Dispatched {
                    domain,
                    run_id: reference.run_id,
                    cancelled_restart,
                },
            })
            .await?;
        return Ok(());
    }

    let root_target = StopTarget {
        path: reference.server.clone(),
        run_id: reference.run_id.clone(),
        domain,
        route: None,
    };

    let (root_reason, root_killed_on_timeout) = wait_root_exit(
        &reference,
        domain,
        &root_target,
        &listener_id,
        full.snapshot.state,
        started,
        deadline,
        input.kill_on_timeout,
        shim_config,
        sender,
    )
    .await?;

    let (subnodes_stopped, killed_subnodes) =
        if domain == HostDomain::Node && wait_mode == StopWaitMode::All && !root_killed_on_timeout {
            let summary = wait_cluster_subnodes(ClusterStopWait {
                root_path: &reference.server,
                root_run_id: &reference.run_id,
                started,
                deadline,
                kill_on_timeout: input.kill_on_timeout,
                shim_config,
                sender,
            })
            .await?;
            (summary.subnodes_stopped, summary.killed_subnodes)
        } else {
            (0, Vec::new())
        };

    sender
        .send(StopEvent::Finished {
            outcome: StopOutcome::Exited {
                domain,
                run_id: reference.run_id,
                reason: root_reason,
                cancelled_restart,
                root_killed_on_timeout,
                subnodes_stopped,
                killed_subnodes,
            },
        })
        .await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn wait_root_exit(
    reference: &ShimRef,
    domain: HostDomain,
    root_target: &StopTarget,
    listener_id: &str,
    initial_state: State,
    started: Instant,
    deadline: Option<tokio::time::Instant>,
    kill_on_timeout: bool,
    shim_config: ShimConfig,
    sender: &StreamSender<StopEvent>,
) -> Result<(ExitReason, bool)> {
    let mut subscription = StatusSubscription::connect(
        StatusInput {
            reference: reference.clone(),
            expected_domain: Some(domain),
            interval_ms: None,
        },
        shim_config,
    )
    .await?;

    let mut latest_state = Some(initial_state);
    let mut announced = false;
    let mut timeout_handled = false;
    let mut escalated = false;

    loop {
        let next = if !timeout_handled
            && let Some(deadline) = deadline
        {
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(deadline) => {
                    timeout_handled = true;
                    let elapsed_secs = started.elapsed().as_secs_f64();
                    if !kill_on_timeout {
                        let state_label = describe_active_state(latest_state.as_ref());
                        return Err(anyhow::anyhow!(
                            "{} is still {state_label}",
                            format_target(root_target)
                        )
                        .context(format!(
                            "timed out waiting for {} to reach exited after {elapsed_secs:.1}s",
                            domain.short_name()
                        )));
                    }
                    let (kill_result, _) = shim::call::<KillResult>(Request::Kill(ControlInput {
                        reference: reference.clone(),
                        expected_domain: Some(domain),
                        listener_id: listener_id.to_owned(),
                        command_id: uuid::Uuid::new_v4().to_string(),
                    }))
                    .await
                    .context("failed to escalate stop timeout to kill")?;
                    escalated = kill_result == KillResult::Accepted;
                    if escalated {
                        sender
                            .send(StopEvent::EscalatingKill {
                                elapsed_secs,
                                root_timed_out: true,
                                targets: vec![root_target.clone()],
                            })
                            .await?;
                    }
                    // Once timeout is handled, drain remaining status frames without re-triggering.
                    subscription.next().await?
                }
                item = subscription.next() => item?,
            }
        } else {
            subscription.next().await?
        };

        let Some(snapshot) = next else {
            bail!("state Channel ended before reaching exited");
        };
        if let State::Exited { reason } = snapshot.state {
            if announced {
                sender
                    .send(StopEvent::TargetExited {
                        path: root_target.path.clone(),
                        run_id: root_target.run_id.clone(),
                        reason: reason.clone(),
                    })
                    .await?;
            }
            return Ok((reason, escalated));
        }
        latest_state = Some(snapshot.state);
        if !announced {
            announced = true;
            sender
                .send(StopEvent::Waiting {
                    target: root_target.clone(),
                })
                .await?;
        }
    }
}
