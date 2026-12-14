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
    builtin::TargetArg,
    focus::{FocusTarget, SeenCursors},
    watch::ActiveWatch,
};
use crate::{commands::supports::managed::shim_support, output::shared::workspace::format_exit};

/// Result of a session-level one-shot focus control action (`@kill` or `Ctrl+C`).
pub(super) enum FocusAction {
    Command(CommandResult),
    Kill(KillResult),
}

/// Completed outcome of an asynchronous `@status` / `@launch` / `@stop <target>` / `@kill <target>`
/// / `@switch <target>` operation executed in the session's background tasks.
pub(super) enum OpOutcome {
    Status {
        label: Option<String>,
        result: Result<StatusQueryOutput>,
    },
    Launch {
        label: String,
        result: Result<LaunchSuccess>,
    },
    Stop {
        label: String,
        result: Result<TargetedAction>,
    },
    Kill {
        label: String,
        result: Result<TargetedAction>,
    },
    Switch {
        seq: u64,
        result: Result<SwitchReady>,
    },
}

/// Successful background `@launch <target>` outcome.
pub(super) struct LaunchSuccess {
    pub(super) reference: ShimRef,
    pub(super) initial_cursor: u64,
    pub(super) warnings: Vec<String>,
    pub(super) cluster_issues: Vec<String>,
}

/// Outcome of `@stop <target>` or `@kill <target>`.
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

/// Queries status for the currently monitored focus (`target = None`), `Root`, or a cluster child.
pub(super) async fn run_status(
    executor: Executor,
    root_path: PathBuf,
    root_domain: HostDomain,
    active_focus: FocusTarget,
    target: Option<TargetArg>,
) -> OpOutcome {
    match target {
        None => {
            let label = active_focus.status_card_label(root_domain);
            let server = active_focus.server_path(&root_path).to_path_buf();
            let domain = active_focus.domain(root_domain);
            let result = shim_support::status_query(&executor, server, Some(domain), false).await;
            OpOutcome::Status { label, result }
        }
        Some(TargetArg::Root) => {
            let result =
                shim_support::status_query(&executor, root_path, Some(HostDomain::Node), false)
                    .await;
            OpOutcome::Status {
                label: Some("Root".to_owned()),
                result,
            }
        }
        Some(TargetArg::Subserver(segments)) => {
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

/// Launches either `Root` or a cluster subserver asynchronously via `shim::Launch`.
pub(super) async fn run_launch(
    executor: Executor,
    root_path: PathBuf,
    target: TargetArg,
) -> OpOutcome {
    let (label, server, launch_target, cluster_child) = match target {
        TargetArg::Root => ("Root".to_owned(), root_path, LaunchTarget::Node, None),
        TargetArg::Subserver(segments) => {
            let fallback_label = format!("@{}", segments.join("/"));
            let resolved = match resolve_cluster_child(&executor, &root_path, segments).await {
                Ok(resolved) => resolved,
                Err(error) => {
                    return OpOutcome::Launch {
                        label: fallback_label,
                        result: Err(error),
                    };
                }
            };
            let label = format!("@{}", resolved.route_path.join("/"));
            let launch_target = match resolved.domain {
                HostDomain::Server => LaunchTarget::Server {
                    options: Default::default(),
                },
                HostDomain::Node => LaunchTarget::Node,
            };
            let child_ref = resolved.child_ref();
            (label, resolved.target, launch_target, Some(child_ref))
        }
    };
    let result = async {
        let mut events = executor
            .call::<shim::Launch>(LaunchInput {
                server,
                target: launch_target,
                overrides: LaunchOverrides::default(),
                auth: Default::default(),
                launch_request_id: uuid::Uuid::new_v4().to_string(),
                no_cluster: false,
                cluster_child,
            })
            .await?;
        let mut warnings = Vec::new();
        let mut cluster_issues = Vec::new();
        let mut launched = None;
        while let Some(event) = events.next().await {
            match event? {
                LaunchEvent::Progress { .. } | LaunchEvent::Starting => {}
                LaunchEvent::Warning(warning) => match warning {
                    shim::LaunchWarning::JvmOverride(warning) => warnings.push(format!(
                        "`{}` appears before `{}`; Java may let the later option take precedence",
                        warning.earlier_flag, warning.later_flag
                    )),
                    shim::LaunchWarning::ClusterAuthOverridden {
                        route,
                        parent_api_url,
                    } => warnings.push(format!(
                        "explicit `authlib-injector.apiUrl` overrides parent cluster `overrideAuth` (`{parent_api_url}`) for route `{route}`"
                    )),
                },
                LaunchEvent::ClusterIssue(issue) => {
                    cluster_issues.push(format!("route `{}`: {}", issue.route, issue.message))
                }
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
    OpOutcome::Launch { label, result }
}

/// Stops `Root` or a cluster subserver asynchronously; delegates to `active_focus` when targeting
/// the currently monitored server, otherwise reuses `shim::Stop` with `StopWaitMode::None`.
pub(super) async fn run_stop_target(
    executor: Executor,
    root_path: PathBuf,
    active_server: PathBuf,
    target: TargetArg,
) -> OpOutcome {
    let (label, server, domain) = match target {
        TargetArg::Root => ("Root".to_owned(), root_path, HostDomain::Node),
        TargetArg::Subserver(segments) => {
            let fallback_label = format!("@{}", segments.join("/"));
            let resolved = match resolve_cluster_child(&executor, &root_path, segments).await {
                Ok(resolved) => resolved,
                Err(error) => {
                    return OpOutcome::Stop {
                        label: fallback_label,
                        result: Err(error),
                    };
                }
            };
            (
                format!("@{}", resolved.route_path.join("/")),
                resolved.target,
                resolved.domain,
            )
        }
    };
    if server == active_server {
        return OpOutcome::Stop {
            label,
            result: Ok(TargetedAction::RouteToFocus { server }),
        };
    }
    let result = async {
        let mut events = executor
            .call::<shim::Stop>(StopInput {
                server,
                expected_domain: Some(domain),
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
            StopOutcome::AlreadyStopped { .. } => format!("{label} is already stopped"),
            StopOutcome::Dispatched {
                cancelled_restart: true,
                ..
            } => format!("Cancelled pending auto-restart for {label}"),
            StopOutcome::Dispatched {
                cancelled_restart: false,
                ..
            } => format!("Sent graceful stop to {label}"),
            StopOutcome::Exited { .. } => format!("{label} stopped"),
        };
        Ok(TargetedAction::Notice(message))
    }
    .await;
    OpOutcome::Stop { label, result }
}

/// Force-kills `Root` or a cluster subserver asynchronously; delegates to `active_focus` when
/// targeting the currently monitored server.
pub(super) async fn run_kill_target(
    executor: Executor,
    root_path: PathBuf,
    active_server: PathBuf,
    listener_id: String,
    target: TargetArg,
) -> OpOutcome {
    let (label, server, domain) = match target {
        TargetArg::Root => ("Root".to_owned(), root_path, HostDomain::Node),
        TargetArg::Subserver(segments) => {
            let fallback_label = format!("@{}", segments.join("/"));
            let resolved = match resolve_cluster_child(&executor, &root_path, segments).await {
                Ok(resolved) => resolved,
                Err(error) => {
                    return OpOutcome::Kill {
                        label: fallback_label,
                        result: Err(error),
                    };
                }
            };
            (
                format!("@{}", resolved.route_path.join("/")),
                resolved.target,
                resolved.domain,
            )
        }
    };
    if server == active_server {
        return OpOutcome::Kill {
            label,
            result: Ok(TargetedAction::RouteToFocus { server }),
        };
    }
    let result = async {
        let status = shim_support::full_status(&executor, server, Some(domain)).await?;
        let FullStatusOutput::Managed(full) = status else {
            return Ok(TargetedAction::Notice(format!("{label} is not running")));
        };
        if full.snapshot.state.is_exited() {
            return Ok(TargetedAction::Notice(format!("{label} is already stopped")));
        }
        let kill = shim_support::send_kill(
            &executor,
            &full.snapshot.reference,
            Some(domain),
            &listener_id,
            uuid::Uuid::new_v4().to_string(),
        )
        .await?;
        let message = match kill {
            KillResult::AlreadyExited => format!("{label} has already exited"),
            KillResult::Accepted => format!("Force-killed {label}"),
        };
        Ok(TargetedAction::Notice(message))
    }
    .await;
    OpOutcome::Kill { label, result }
}

/// Resolves and opens a replacement [`ActiveWatch`] for `@switch <target>` without disturbing
/// the currently active watch until handshakes succeed and the target is confirmed still open.
#[allow(clippy::too_many_arguments)]
pub(super) async fn run_switch(
    seq: u64,
    watch_id: u64,
    executor: Executor,
    root_path: PathBuf,
    target: TargetArg,
    seen_cursors: SeenCursors,
    history_lines: usize,
) -> OpOutcome {
    let result = async {
        let (focus, server, domain, label, launch_arg) = match target {
            TargetArg::Root => (
                FocusTarget::Root,
                root_path.clone(),
                HostDomain::Node,
                "Root".to_owned(),
                "root".to_owned(),
            ),
            TargetArg::Subserver(segments) => {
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
                    route_str,
                )
            }
        };

        let status = shim_support::full_status(&executor, server, Some(domain)).await?;
        let FullStatusOutput::Managed(full) = status else {
            bail!("{label} is not running; use `@launch {launch_arg}` to start it");
        };
        if let State::Exited { reason } = &full.snapshot.state {
            bail!(
                "{label} has exited ({}); use `@launch {launch_arg}` to start a new instance",
                format_exit(reason)
            );
        }

        let reference = full.snapshot.reference;
        let log_mode = seen_cursors.log_open_mode(&reference, history_lines);
        let (watch, initial_snapshot) =
            ActiveWatch::open(watch_id, &executor, focus, reference, domain, log_mode).await?;
        if let State::Exited { reason } = &initial_snapshot.state {
            bail!(
                "{label} exited while switching ({}); use `@launch {launch_arg}` to start a new instance",
                format_exit(reason)
            );
        }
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
