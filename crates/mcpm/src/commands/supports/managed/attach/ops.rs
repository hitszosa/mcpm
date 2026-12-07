//! Non-blocking cluster control, status query, and focus switch RPC handlers for `attach`.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use kacco::{
    operations::{
        cluster::{ResolveChild, ResolveChildInput, ResolvedClusterChild},
        shim::{
            self, CommandPayload, CommandResult, CommandVisibility, FullStatusOutput, Inspect,
            InspectInput, KillResult, LaunchEvent, LaunchInput, LaunchOverrides, LaunchTarget,
            ShimRef, Snapshot, State, StopEvent, StopInput, StopOutcome, StopWaitMode,
        },
        status::StatusQueryOutput,
    },
    workspace::HostDomain,
};
use kacco_exec::service::Executor;

use super::{
    focus::{FocusTarget, SeenCursors},
    watch::ActiveWatch,
};
use crate::{commands::supports::managed::shim_support, display::workspace::format_exit};

/// Result of a session-level one-shot focus control action (`@kill` or `Ctrl+C`).
pub(super) enum FocusAction {
    Command(CommandResult),
    Kill(KillResult),
}

/// Completed outcome of an asynchronous `@status` / `@launch` / `@stop <sub>` / `@kill <sub>` /
/// `@switch` operation executed in the session's background `JoinSet`.
pub(super) enum OpOutcome {
    Status {
        label: Option<String>,
        result: Result<StatusQueryOutput>,
    },
    Launch {
        route: String,
        result: Result<LaunchSuccess>,
    },
    Stop {
        route: String,
        result: Result<TargetedAction>,
    },
    Kill {
        route: String,
        result: Result<TargetedAction>,
    },
    Switch {
        seq: u64,
        result: Result<SwitchReady>,
    },
}

/// Successful background `@launch <subserver>` outcome.
pub(super) struct LaunchSuccess {
    pub(super) reference: ShimRef,
    pub(super) initial_cursor: u64,
    pub(super) warnings: Vec<String>,
    pub(super) cluster_issues: Vec<String>,
}

/// Outcome of `@stop <subserver>` or `@kill <subserver>`.
pub(super) enum TargetedAction {
    /// Target resolved to the currently monitored workspace; route through the active watch using
    /// this session's `listener_id`.
    RouteToFocus { server: PathBuf },
    /// Non-focused target completed asynchronously; display this concise notice.
    Notice(String),
}

/// Prepared replacement [`ActiveWatch`] ready to be atomically swapped into the session.
pub(super) struct SwitchReady {
    pub(super) watch: ActiveWatch,
    pub(super) initial_snapshot: Snapshot,
}

/// Resolves a cluster route relative to `root` without adding CLI `./@` filesystem hints.
pub(super) async fn resolve_cluster_child(
    executor: &Executor,
    root: &Path,
    segments: Vec<String>,
) -> Result<ResolvedClusterChild> {
    let raw = segments.join("/");
    executor
        .call::<ResolveChild>(ResolveChildInput {
            root: root.to_path_buf(),
            raw,
            segments,
        })
        .await
}

/// Queries status for either the currently monitored focus (`route = None`) or a cluster child
/// (`route = Some(segments)`).
pub(super) async fn run_status(
    executor: Executor,
    root_path: PathBuf,
    root_domain: HostDomain,
    active_focus: FocusTarget,
    route: Option<Vec<String>>,
) -> OpOutcome {
    match route {
        None => {
            let label = active_focus.status_card_label(root_domain);
            let target = active_focus.server_path(&root_path).to_path_buf();
            let domain = active_focus.domain(root_domain);
            let result = shim_support::status_query(&executor, target, Some(domain), false).await;
            OpOutcome::Status { label, result }
        }
        Some(segments) => {
            let fallback_label = format!("@{}", segments.join("/"));
            match resolve_cluster_child(&executor, &root_path, segments).await {
                Ok(resolved) => {
                    let label = Some(format!("@{}", resolved.route_path.join("/")));
                    let result = shim_support::status_query(
                        &executor,
                        resolved.target,
                        Some(resolved.domain),
                        false,
                    )
                    .await;
                    OpOutcome::Status { label, result }
                }
                Err(error) => OpOutcome::Status {
                    label: Some(fallback_label),
                    result: Err(error),
                },
            }
        }
    }
}

/// Launches a cluster subserver asynchronously using `ResolveChild` + `shim::Launch`.
pub(super) async fn run_launch(
    executor: Executor,
    root_path: PathBuf,
    segments: Vec<String>,
) -> OpOutcome {
    let fallback_route = segments.join("/");
    let resolved = match resolve_cluster_child(&executor, &root_path, segments).await {
        Ok(resolved) => resolved,
        Err(error) => {
            return OpOutcome::Launch {
                route: fallback_route,
                result: Err(error),
            };
        }
    };
    let route = resolved.route_path.join("/");
    let target = match resolved.domain {
        HostDomain::Server => LaunchTarget::Server {
            options: Default::default(),
        },
        HostDomain::Node => LaunchTarget::Node,
    };
    let result = async {
        let mut events = executor
            .call::<shim::Launch>(LaunchInput {
                server: resolved.target.clone(),
                target,
                overrides: LaunchOverrides::default(),
                launch_request_id: uuid::Uuid::new_v4().to_string(),
                no_cluster: false,
                cluster_child: Some(resolved.child_ref()),
            })
            .await?;
        let mut warnings = Vec::new();
        let mut cluster_issues = Vec::new();
        let mut launched = None;
        while let Some(event) = events.next().await {
            match event? {
                LaunchEvent::Progress { .. } | LaunchEvent::Starting => {}
                LaunchEvent::Warning(warning) => warnings.push(format!(
                    "`{}` appears before `{}`; Java may let the later option take precedence",
                    warning.earlier_flag, warning.later_flag
                )),
                LaunchEvent::ClusterIssue(issue) => cluster_issues.push(format!(
                    "route `{}`: {}",
                    issue.route, issue.message
                )),
                LaunchEvent::Launched(value) => launched = Some(value),
            }
        }
        let launched = launched.context("launch ended without a shim handle")?;
        Ok(LaunchSuccess {
            reference: launched.reference,
            initial_cursor: launched.initial_cursor,
            warnings,
            cluster_issues,
        })
    }
    .await;
    OpOutcome::Launch { route, result }
}

/// Stops a cluster subserver asynchronously; delegates to `active_focus` when targeting the
/// currently monitored server, otherwise reuses `shim::Stop` with `StopWaitMode::None`.
pub(super) async fn run_stop_subserver(
    executor: Executor,
    root_path: PathBuf,
    active_server: PathBuf,
    segments: Vec<String>,
) -> OpOutcome {
    let fallback_route = segments.join("/");
    let resolved = match resolve_cluster_child(&executor, &root_path, segments).await {
        Ok(resolved) => resolved,
        Err(error) => {
            return OpOutcome::Stop {
                route: fallback_route,
                result: Err(error),
            };
        }
    };
    let route = resolved.route_path.join("/");
    if resolved.target == active_server {
        return OpOutcome::Stop {
            route,
            result: Ok(TargetedAction::RouteToFocus {
                server: resolved.target,
            }),
        };
    }
    let result = async {
        let mut events = executor
            .call::<shim::Stop>(StopInput {
                server: resolved.target,
                expected_domain: Some(resolved.domain),
                wait: Some(StopWaitMode::None),
                timeout_ms: None,
                kill_on_timeout: false,
            })
            .await?;
        let mut finished = None;
        while let Some(event) = events.next().await {
            if let StopEvent::Finished { outcome } = event? {
                finished = Some(outcome);
            }
        }
        let outcome = finished.context("stop stream ended without a completion outcome")?;
        let message = match outcome {
            StopOutcome::AlreadyStopped { .. } => format!("@{route} is already stopped"),
            StopOutcome::Dispatched {
                cancelled_restart: true,
                ..
            } => format!("Cancelled pending auto-restart for @{route}"),
            StopOutcome::Dispatched {
                cancelled_restart: false,
                ..
            } => format!("Sent graceful stop to @{route}"),
            StopOutcome::Exited { .. } => format!("@{route} stopped"),
        };
        Ok(TargetedAction::Notice(message))
    }
    .await;
    OpOutcome::Stop { route, result }
}

/// Force-kills a cluster subserver asynchronously; delegates to `active_focus` when targeting the
/// currently monitored server.
pub(super) async fn run_kill_subserver(
    executor: Executor,
    root_path: PathBuf,
    active_server: PathBuf,
    listener_id: String,
    segments: Vec<String>,
) -> OpOutcome {
    let fallback_route = segments.join("/");
    let resolved = match resolve_cluster_child(&executor, &root_path, segments).await {
        Ok(resolved) => resolved,
        Err(error) => {
            return OpOutcome::Kill {
                route: fallback_route,
                result: Err(error),
            };
        }
    };
    let route = resolved.route_path.join("/");
    if resolved.target == active_server {
        return OpOutcome::Kill {
            route,
            result: Ok(TargetedAction::RouteToFocus {
                server: resolved.target,
            }),
        };
    }
    let result = async {
        let status =
            shim_support::full_status(&executor, resolved.target, Some(resolved.domain)).await?;
        let FullStatusOutput::Managed(full) = status else {
            return Ok(TargetedAction::Notice(format!("@{route} is not running")));
        };
        if full.snapshot.state.is_exited() {
            return Ok(TargetedAction::Notice(format!(
                "@{route} is already stopped"
            )));
        }
        let kill = shim_support::send_kill(
            &executor,
            &full.snapshot.reference,
            Some(resolved.domain),
            &listener_id,
            uuid::Uuid::new_v4().to_string(),
        )
        .await?;
        let message = match kill {
            KillResult::AlreadyExited => format!("@{route} has already exited"),
            KillResult::Accepted => format!("Force-killed @{route}"),
        };
        Ok(TargetedAction::Notice(message))
    }
    .await;
    OpOutcome::Kill { route, result }
}

/// Resolves and opens a replacement [`ActiveWatch`] for `@switch [subserver]` without disturbing
/// the currently active watch until handshakes succeed.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_switch(
    seq: u64,
    watch_id: u64,
    executor: Executor,
    root_path: PathBuf,
    route: Option<Vec<String>>,
    seen_cursors: SeenCursors,
    history_lines: usize,
) -> OpOutcome {
    let result = async {
        let (focus, server, domain, label, launch_hint) = match route {
            None => (
                FocusTarget::Root,
                root_path.clone(),
                HostDomain::Node,
                "Root".to_owned(),
                None,
            ),
            Some(segments) => {
                let resolved = resolve_cluster_child(&executor, &root_path, segments).await?;
                let route_str = resolved.route_path.join("/");
                let focus = FocusTarget::Child {
                    route_path: resolved.route_path,
                    server: resolved.target.clone(),
                    domain: resolved.domain,
                };
                (
                    focus,
                    resolved.target,
                    resolved.domain,
                    format!("@{route_str}"),
                    Some(route_str),
                )
            }
        };

        let status = shim_support::full_status(&executor, server, Some(domain)).await?;
        let FullStatusOutput::Managed(full) = status else {
            if let Some(route_str) = launch_hint {
                bail!("{label} is not running; use `@launch {route_str}` to start it");
            }
            bail!("Root is not running");
        };
        if let State::Exited { reason } = &full.snapshot.state {
            if let Some(route_str) = launch_hint {
                bail!(
                    "{label} has exited ({}); use `@launch {route_str}` to start a new instance",
                    format_exit(reason)
                );
            }
            bail!("Root has exited ({})", format_exit(reason));
        }

        let reference = full.snapshot.reference;
        let log_mode = seen_cursors.log_open_mode(&reference, history_lines);
        let (watch, initial_snapshot) =
            ActiveWatch::open(watch_id, &executor, focus, reference, domain, log_mode).await?;
        Ok(SwitchReady {
            watch,
            initial_snapshot,
        })
    }
    .await;
    OpOutcome::Switch { seq, result }
}

/// Executes Ctrl+C escalation (graceful stop while running/restarting, force-kill while stopping)
/// against the currently monitored workspace.
pub(super) async fn run_interrupt(
    executor: Executor,
    reference: ShimRef,
    expected_domain: Option<HostDomain>,
    listener_id: String,
    command_id: String,
) -> Result<FocusAction> {
    let info = executor
        .call::<Inspect>(InspectInput {
            server: Some(reference.server.clone()),
            run_id: Some(reference.run_id.clone()),
            expected_domain,
        })
        .await?;
    match info.state {
        State::Running { .. } | State::Restarting { .. } if !info.state.is_stopping() => {
            shim_support::send_command(
                &executor,
                &reference,
                expected_domain,
                &listener_id,
                command_id,
                CommandPayload::GracefulStop,
                CommandVisibility::User,
            )
            .await
            .map(FocusAction::Command)
        }
        State::Running { .. }
        | State::Restarting { .. }
        | State::Stopping { .. }
        | State::Killing => shim_support::send_kill(
            &executor,
            &reference,
            expected_domain,
            &listener_id,
            command_id,
        )
        .await
        .map(FocusAction::Kill),
        State::Exited { .. } => Ok(FocusAction::Kill(KillResult::AlreadyExited)),
    }
}
