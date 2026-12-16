//! Dynamic concurrent recursive wait and timeout escalation for cascaded Velocity cluster shutdowns.
//!
//! Consumes finalized [`ClusterShutdownReceipt`] records persisted by each exiting Velocity Node
//! shim, deduplicating shared DAG targets and preventing cycles while streaming live `Waiting`,
//! `TargetExited`, and `EscalatingKill` events to the caller.

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Instant,
};

use anyhow::{Context, Result};
use kacco_exec::{error::CombinedError, operation::StreamSender};
use tokio::task::JoinSet;

use crate::{
    config::ShimConfig,
    operations::shim::{
        ControlInput, ExitReason, FullStatusInput, FullStatusOutput, KillResult, ShimRef, State,
        StatusInput, StopEvent, StopTarget,
    },
    shim::{
        self, Request, StatusSubscription,
        cluster_state::{self, DispatchedChildStop, FailedChildStop},
    },
    workspace::HostDomain,
};

// region: wait_cluster_subnodes

/// Waits concurrently and recursively for every cluster subnode stopped by `root_path` (`root_run_id`).
pub(crate) async fn wait_cluster_subnodes(req: ClusterStopWait<'_>) -> Result<ClusterStopSummary> {
    let mut state = Coordinator {
        started: req.started,
        shim_config: req.shim_config,
        sender: req.sender.clone(),
        listener_id: uuid::Uuid::new_v4().to_string(),
        visited: HashSet::from([(req.root_path.to_path_buf(), req.root_run_id.to_owned())]),
        next_seq: 0,
        active: BTreeMap::new(),
        tasks: JoinSet::new(),
        failures: Vec::new(),
        timeout_handled: false,
        subnodes_stopped: 0,
        waited_any_active: false,
        killed_subnodes: Vec::new(),
    };

    state
        .enqueue_node_children(req.root_path, req.root_run_id, None)
        .await?;

    while !state.tasks.is_empty() {
        let joined = if !state.timeout_handled
            && let Some(deadline) = req.deadline
        {
            tokio::select! {
                biased;
                _ = tokio::time::sleep_until(deadline) => {
                    let elapsed_secs = req.started.elapsed().as_secs_f64();
                    if !req.kill_on_timeout {
                        state.tasks.abort_all();
                        return Err(state.build_timeout_error(elapsed_secs));
                    }
                    state.escalate_remaining(elapsed_secs).await?;
                    continue;
                }
                joined = state.tasks.join_next() => joined,
            }
        } else {
            state.tasks.join_next().await
        };

        let Some(joined) = joined else {
            break;
        };
        let task_result = joined.context("cluster subnode wait task panicked")?;
        match task_result {
            Ok(completed) => {
                state.active.remove(&completed.seq);
                state.subnodes_stopped += 1;
                if completed.was_live {
                    state.waited_any_active = true;
                }
                if completed.target.domain == HostDomain::Node {
                    state
                        .enqueue_node_children(
                            &completed.target.path,
                            &completed.target.run_id,
                            completed.target.route.as_deref(),
                        )
                        .await?;
                }
            }
            Err((seq, target, error)) => {
                state.active.remove(&seq);
                state.failures.push(
                    error.context(format!("failed while waiting for {}", format_target(&target))),
                );
            }
        }
    }

    if !state.failures.is_empty() {
        let count = state.failures.len();
        let noun = if count == 1 { "subnode" } else { "subnodes" };
        return Err(combine_errors(
            state.failures,
            format!("failed to confirm clean exit for {count} cluster {noun}"),
        ));
    }

    Ok(ClusterStopSummary {
        subnodes_stopped: state.subnodes_stopped,
        waited_any_active: state.waited_any_active,
        killed_subnodes: state.killed_subnodes,
    })
}

/// Parameters for waiting on cascaded cluster subnodes of an exited root Velocity Node.
pub(crate) struct ClusterStopWait<'a> {
    pub root_path: &'a Path,
    pub root_run_id: &'a str,
    pub started: Instant,
    pub deadline: Option<tokio::time::Instant>,
    pub kill_on_timeout: bool,
    pub shim_config: ShimConfig,
    pub sender: &'a StreamSender<StopEvent>,
}

/// Summary returned after all cascaded cluster subnodes have exited.
pub(crate) struct ClusterStopSummary {
    /// Total distinct cascaded subnodes accounted for in this stop tree.
    pub subnodes_stopped: usize,
    /// `true` when at least one subnode was observed still active and waited on during this call.
    pub waited_any_active: bool,
    /// Cascaded subnodes that were force-killed after exceeding `--timeout`.
    pub killed_subnodes: Vec<StopTarget>,
}

// endregion

struct Coordinator {
    started: Instant,
    shim_config: ShimConfig,
    sender: StreamSender<StopEvent>,
    listener_id: String,
    visited: HashSet<(PathBuf, String)>,
    next_seq: usize,
    active: BTreeMap<usize, ActiveEntry>,
    tasks: JoinSet<std::result::Result<CompletedSubnode, (usize, StopTarget, anyhow::Error)>>,
    failures: Vec<anyhow::Error>,
    timeout_handled: bool,
    subnodes_stopped: usize,
    waited_any_active: bool,
    killed_subnodes: Vec<StopTarget>,
}

impl Coordinator {
    async fn enqueue_node_children(
        &mut self,
        node_path: &Path,
        node_run_id: &str,
        parent_route: Option<&str>,
    ) -> Result<()> {
        let Some(receipt) = cluster_state::read_finalized_shutdown(node_path, node_run_id).await?
        else {
            return Ok(());
        };
        if !receipt.triggered {
            return Ok(());
        }

        for failure in receipt.failures {
            self.failures
                .push(format_dispatch_failure(parent_route, &failure));
        }

        let mut newly_enqueued = Vec::new();
        for child in receipt.dispatched {
            if !self
                .visited
                .insert((child.path.clone(), child.run_id.clone()))
            {
                continue;
            }
            let route = compose_route(parent_route, &child);
            let target = StopTarget {
                path: child.path,
                run_id: child.run_id,
                domain: child.domain,
                route,
            };
            let seq = self.next_seq;
            self.next_seq += 1;
            let latest_state = Arc::new(Mutex::new(None));
            self.active.insert(
                seq,
                ActiveEntry {
                    target: target.clone(),
                    latest_state: latest_state.clone(),
                },
            );
            newly_enqueued.push(target.clone());

            let shim_config = self.shim_config;
            let sender = self.sender.clone();
            self.tasks.spawn(async move {
                match observe_subnode(seq, target.clone(), shim_config, latest_state, sender).await
                {
                    Ok(completed) => Ok(completed),
                    Err(error) => Err((seq, target, error)),
                }
            });
        }

        // If global timeout escalation already happened before a nested node finished graceful
        // teardown, escalate any newly discovered live grandchildren and notify the frontend.
        if self.timeout_handled && !newly_enqueued.is_empty() {
            let killed = kill_targets(&newly_enqueued, &self.listener_id).await?;
            if !killed.is_empty() {
                self.sender
                    .send(StopEvent::EscalatingKill {
                        elapsed_secs: self.started.elapsed().as_secs_f64(),
                        root_timed_out: false,
                        targets: killed.clone(),
                    })
                    .await?;
                self.killed_subnodes.extend(killed);
            }
        }

        Ok(())
    }

    async fn escalate_remaining(&mut self, elapsed_secs: f64) -> Result<()> {
        self.timeout_handled = true;
        let targets: Vec<StopTarget> = self
            .active
            .values()
            .map(|entry| entry.target.clone())
            .collect();
        if targets.is_empty() {
            return Ok(());
        }
        let killed = kill_targets(&targets, &self.listener_id).await?;
        if !killed.is_empty() {
            self.sender
                .send(StopEvent::EscalatingKill {
                    elapsed_secs,
                    root_timed_out: false,
                    targets: killed.clone(),
                })
                .await?;
            self.killed_subnodes.extend(killed);
        }
        Ok(())
    }

    fn build_timeout_error(&mut self, elapsed_secs: f64) -> anyhow::Error {
        let mut branches = Vec::with_capacity(self.active.len() + self.failures.len());
        for entry in self.active.values() {
            let state_label = describe_active_state(entry.latest_state.lock().unwrap().as_ref());
            branches.push(anyhow::anyhow!(
                "{} is still {state_label}",
                format_target(&entry.target)
            ));
        }
        branches.append(&mut self.failures);
        let count = branches.len().max(1);
        let noun = if count == 1 { "subnode" } else { "subnodes" };
        combine_errors(
            branches,
            format!("timed out waiting for {count} {noun} to exit after {elapsed_secs:.1}s"),
        )
    }
}

struct ActiveEntry {
    target: StopTarget,
    latest_state: Arc<Mutex<Option<State>>>,
}

struct CompletedSubnode {
    seq: usize,
    target: StopTarget,
    was_live: bool,
}

async fn observe_subnode(
    seq: usize,
    target: StopTarget,
    shim_config: ShimConfig,
    latest_state: Arc<Mutex<Option<State>>>,
    sender: StreamSender<StopEvent>,
) -> Result<CompletedSubnode> {
    if is_run_already_retired(&target).await? {
        return Ok(CompletedSubnode {
            seq,
            target,
            was_live: false,
        });
    }

    let mut subscription = match StatusSubscription::connect(
        StatusInput {
            reference: ShimRef {
                server: target.path.clone(),
                run_id: target.run_id.clone(),
            },
            expected_domain: Some(target.domain),
            interval_ms: None,
        },
        shim_config,
    )
    .await
    {
        Ok(subscription) => subscription,
        Err(error) => {
            // If the subnode finished exiting and was concurrently relaunched under a new run_id
            // (or had its run directory cleaned) between `is_run_already_retired` and `connect`,
            // re-check `full_status` before treating it as a failure.
            if is_run_already_retired(&target).await.unwrap_or(false) {
                return Ok(CompletedSubnode {
                    seq,
                    target,
                    was_live: false,
                });
            }
            return Err(error);
        }
    };

    let mut announced = false;
    while let Some(snapshot) = subscription.next().await? {
        if let State::Exited { reason } = snapshot.state {
            if announced {
                sender
                    .send(StopEvent::TargetExited {
                        path: target.path.clone(),
                        run_id: target.run_id.clone(),
                        reason,
                    })
                    .await?;
            }
            return Ok(CompletedSubnode {
                seq,
                target,
                was_live: announced,
            });
        }
        *latest_state.lock().unwrap() = Some(snapshot.state);
        if !announced {
            announced = true;
            sender
                .send(StopEvent::Waiting {
                    target: target.clone(),
                })
                .await?;
        }
    }

    if announced {
        sender
            .send(StopEvent::TargetExited {
                path: target.path.clone(),
                run_id: target.run_id.clone(),
                reason: ExitReason::Exited,
            })
            .await?;
    }
    Ok(CompletedSubnode {
        seq,
        target,
        was_live: announced,
    })
}

/// Checks whether `target.run_id` has already exited (including when the workspace was later
/// relaunched under a newer `run_id` or has no managed run record).
async fn is_run_already_retired(target: &StopTarget) -> Result<bool> {
    let status = shim::full_status(FullStatusInput {
        server: target.path.clone(),
        expected_domain: Some(target.domain),
    })
    .await?;
    Ok(match status {
        FullStatusOutput::NoManagedRun { .. } => true,
        FullStatusOutput::Managed(full) => {
            full.snapshot.reference.run_id != target.run_id
                || (full.snapshot.state.is_exited() && full.live.is_none())
        }
    })
}

async fn kill_targets(targets: &[StopTarget], listener_id: &str) -> Result<Vec<StopTarget>> {
    let mut set = JoinSet::new();
    for (index, target) in targets.iter().cloned().enumerate() {
        let listener_id = listener_id.to_owned();
        set.spawn(async move {
            if is_run_already_retired(&target).await? {
                return Ok::<_, anyhow::Error>((index, target, false));
            }
            let result = match shim::call::<KillResult>(Request::Kill(ControlInput {
                reference: ShimRef {
                    server: target.path.clone(),
                    run_id: target.run_id.clone(),
                },
                expected_domain: Some(target.domain),
                listener_id,
                command_id: uuid::Uuid::new_v4().to_string(),
            }))
            .await
            {
                Ok((kill_result, _)) => kill_result == KillResult::Accepted,
                Err(_) if is_run_already_retired(&target).await.unwrap_or(false) => false,
                Err(error) => {
                    return Err(error).with_context(|| {
                        format!(
                            "failed to escalate stop timeout to kill for {}",
                            format_target(&target)
                        )
                    });
                }
            };
            Ok((index, target, result))
        });
    }

    let mut accepted = Vec::new();
    while let Some(joined) = set.join_next().await {
        let (index, target, was_accepted) = joined.context("subnode kill task panicked")??;
        if was_accepted {
            accepted.push((index, target));
        }
    }
    accepted.sort_by_key(|(index, _)| *index);
    Ok(accepted.into_iter().map(|(_, target)| target).collect())
}

fn compose_route(parent_route: Option<&str>, child: &DispatchedChildStop) -> Option<String> {
    let segment = child.routes.first().map(String::as_str)?;
    Some(match parent_route {
        Some(prefix) => format!("{prefix}/{segment}"),
        None => format!("@{segment}"),
    })
}

fn format_dispatch_failure(parent_route: Option<&str>, failure: &FailedChildStop) -> anyhow::Error {
    let route = failure.routes.first().map(|segment| match parent_route {
        Some(prefix) => format!("{prefix}/{segment}"),
        None => format!("@{segment}"),
    });
    match route {
        Some(route) => anyhow::anyhow!(
            "{route} ({}): failed to deliver graceful stop: {}",
            failure.path.display(),
            failure.error
        ),
        None => anyhow::anyhow!(
            "{}: failed to deliver graceful stop: {}",
            failure.path.display(),
            failure.error
        ),
    }
}

pub(crate) fn format_target(target: &StopTarget) -> String {
    match target.route.as_deref() {
        Some(route) => format!(
            "{route} ({}, run {})",
            target.path.display(),
            target.run_id
        ),
        None => format!("{} (run {})", target.path.display(), target.run_id),
    }
}

pub(crate) fn describe_active_state(state: Option<&State>) -> &'static str {
    match state {
        Some(State::Running { .. }) => "running",
        Some(State::Stopping { .. }) => "stopping",
        Some(State::Killing) => "killing",
        Some(State::Restarting { .. }) => "restarting",
        Some(State::Exited { .. }) => "exited",
        None => "active",
    }
}

pub(crate) fn combine_errors(errors: Vec<anyhow::Error>, summary: String) -> anyhow::Error {
    let mut iter = errors.into_iter();
    let Some(first) = iter.next() else {
        return anyhow::anyhow!(summary);
    };
    let Some(second) = iter.next() else {
        return first.context(summary);
    };
    let mut combined = CombinedError::new(first, second);
    for error in iter {
        combined.push(error);
    }
    anyhow::Error::new(combined).context(summary)
}
