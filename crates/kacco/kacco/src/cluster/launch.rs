//! Single-hop recursive Velocity cluster `launch` and single-layer `reload` orchestration.
//!
//! Coordinates deterministic port allocation, 4-tier child launch ordering, lossless
//! `velocity.toml` route synchronization, `.mcpm/run/cluster-state.json` accounting,
//! cycle interception, and non-rollback partial failure bubbling.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    future::Future,
    num::NonZeroU16,
    path::{Path, PathBuf},
    pin::Pin,
};

use anyhow::{Context, Result, bail, ensure};
use kacco_exec::operation::StreamSender;
use kacco_lib::local::{
    managed::{
        journal::WorkspaceLock,
        process::{ArgumentPort, ConfiguredPort, PortSet, PrepareEvent},
    },
    mc::server::{config::ConfigurationOverrides as ServerOverrides, launch as server_launch},
    node::{
        config::{
            self as node_config, ClusterConfig, ClusterPortPolicy, ClusterServerEntry,
            ManagedClusterServer, NodeConfigSnapshot, NodeOverrides, OnStopPolicy,
        },
        velocity_toml::{self, format_host_port},
    },
};
use serde::{Deserialize, Serialize};

use super::{
    ClusterChildRef, ClusterIssue,
    port::{self, ChildRuntimeGate, OsPorts},
};
use crate::{
    config::{BackendConfig, MirrorOverrides},
    operations::shim::{
        AuthLaunchOptions, CommandInput, CommandPayload, CommandResult, CommandStatus,
        CommandVisibility, Communication, FullStatusInput, FullStatusOutput, LaunchEvent,
        LaunchOrigin, LaunchOverrides, LaunchTarget, LaunchWarning, Launched, ProgressUpdate,
        ServerWorkspaceLaunch, ShimRef, ShortcutOverride, State, attach_executable_tip,
        launch_server_workspace, publish_prepare_event, reject_server_only_options_on_node,
    },
    shim::{
        self, LaunchMode, PreparedLaunch, Request,
        cluster_state::{self, ChildStopAction, ClusterRunState, ManagedChildStop},
    },
    workspace::{self, HostDomain, Kind, WorkspaceError},
};

/// In-memory recursion context shared across one Host-side cluster launch or reload.
///
/// Tracks the active ancestor chain for cycle interception, every port reserved or observed
/// during this orchestration, and a lazy point-in-time snapshot of Host OS TCP listeners.
pub(crate) struct ClusterLaunchCtx {
    ancestors: Vec<PathBuf>,
    used_ports: HashSet<u16>,
    os_ports: Option<OsPorts>,
}

impl ClusterLaunchCtx {
    fn new(root: PathBuf) -> Self {
        Self {
            ancestors: vec![root],
            used_ports: HashSet::new(),
            os_ports: None,
        }
    }

    async fn ensure_os_ports(&mut self) -> Result<()> {
        if self.os_ports.is_none() {
            let snapshot = tokio::task::spawn_blocking(OsPorts::snapshot)
                .await
                .context("host port snapshot task panicked")??;
            self.os_ports = Some(snapshot);
        }
        Ok(())
    }

    async fn pick_auto(&mut self, range: &PortSet) -> Result<NonZeroU16> {
        self.ensure_os_ports().await?;
        self.os_ports
            .as_ref()
            .expect("os_ports initialized above")
            .pick_auto(range, &self.used_ports)
    }

    async fn ensure_available(&mut self, port: NonZeroU16, route: &str) -> Result<()> {
        self.ensure_os_ports().await?;
        self.os_ports
            .as_ref()
            .expect("os_ports initialized above")
            .ensure_available(port, &self.used_ports, route)
    }
}

/// Top-level Host entry point for launching a Velocity Node (single-instance or `[cluster]`).
pub(crate) async fn launch_top_level_node(
    server: PathBuf,
    overrides: LaunchOverrides,
    auth: AuthLaunchOptions,
    launch_request_id: String,
    no_cluster: bool,
    backend_config: &BackendConfig,
    sender: &StreamSender<LaunchEvent>,
) -> Result<()> {
    let mut ctx = ClusterLaunchCtx::new(server.clone());
    let request = NodeLaunchRequest {
        server,
        overrides,
        auth,
        launch_request_id,
        no_cluster,
        origin: LaunchOrigin::Direct,
        assigned_port: None,
        require_known_port: false,
        is_top_level: true,
    };
    let outcome = launch_node_inner(request, &mut ctx, backend_config, Some(sender)).await?;
    sender.send(LaunchEvent::Launched(outcome.launched)).await?;
    Ok(())
}

/// Launches one managed cluster child resolved via `@route[/subroute...]` in its direct parent's
/// cluster context (supporting both running and stopped parent Velocity nodes), allocating or
/// enforcing the parent's port policy and synchronizing the direct parent's routes,
/// `cluster-state.json`, and `velocity reload` via `reload_node(..., no_start: true)`.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn launch_cluster_child(
    cluster_child: ClusterChildRef,
    server: PathBuf,
    domain: HostDomain,
    target: LaunchTarget,
    mut overrides: LaunchOverrides,
    auth: AuthLaunchOptions,
    launch_request_id: String,
    no_cluster: bool,
    backend_config: &BackendConfig,
    sender: &StreamSender<LaunchEvent>,
) -> Result<()> {
    let parent = std::fs::canonicalize(&cluster_child.parent)
        .context("failed to resolve parent Velocity node root")?;
    workspace::resolve_host_domain(&parent, Some(HostDomain::Node))?;
    workspace::require_current_node(&parent)?;
    ensure!(
        server != parent,
        "cluster cycle detected: child route {:?} points back to parent node {}",
        cluster_child.route,
        parent.display()
    );

    let parent_read = parent.clone();
    let (parent_snapshot, parent_working_dir) = tokio::task::spawn_blocking(move || {
        read_node_snapshot_and_working_dir(&parent_read, &NodeOverrides::default())
    })
    .await
    .context("parent node configuration read task panicked")??;
    let cluster = parent_snapshot
        .config
        .cluster
        .as_ref()
        .with_context(|| format!("parent node {} has no [cluster] configuration", parent.display()))?;

    let parent_status = shim::full_status(FullStatusInput {
        server: parent.clone(),
        expected_domain: Some(HostDomain::Node),
    })
    .await?;
    let (parent_run_id, parent_running_port) = match &parent_status {
        FullStatusOutput::Managed(full) => match &full.snapshot.state {
            State::Running { .. } if full.live.is_some() => (
                Some(full.snapshot.reference.run_id.clone()),
                port::extract_planned_port(full),
            ),
            State::Exited { .. } if full.live.is_none() => (None, None),
            State::Stopping { .. } | State::Killing | State::Restarting { .. } => bail!(
                "parent Velocity node {} is currently {}; wait until it is running or exited before launching cluster child {:?}",
                parent.display(),
                full.snapshot.state.label().to_ascii_lowercase(),
                cluster_child.route
            ),
            State::Running { .. } | State::Exited { .. } => bail!(
                "parent Velocity node {} is in a transitional state ({}); wait until it is stably running or exited before launching cluster child {:?}",
                parent.display(),
                full.snapshot.state.label().to_ascii_lowercase(),
                cluster_child.route
            ),
        },
        FullStatusOutput::NoManagedRun { .. } => (None, None),
    };

    let parent_auth_api_url =
        resolve_active_parent_auth_api_url(&parent, parent_run_id.as_deref(), &parent_snapshot)?;

    let target_group = build_target_child_group(&parent, cluster, &cluster_child.route, &server, domain)?;

    let target_gate = shim::full_status(FullStatusInput {
        server: server.clone(),
        expected_domain: Some(domain),
    })
    .await
    .and_then(port::evaluate_child_gate)?;
    if let ChildRuntimeGate::Running { .. } = target_gate {
        bail!(
            "cluster child {:?} is already running; use attach to connect",
            cluster_child.route
        );
    }

    let mut ctx = ClusterLaunchCtx::new(parent.clone());
    if parent_run_id.is_some() {
        if let Some(port) = parent_running_port {
            ctx.used_ports.insert(port.get());
        }
    } else {
        let initial_template_bind =
            preflight_velocity_toml_bind_port(&parent_working_dir, &parent_snapshot.config.entry)
                .await?;
        reserve_static_node_self_port(
            &parent_snapshot,
            &parent_working_dir,
            initial_template_bind,
            &mut ctx,
        )?;
    }
    reserve_running_sibling_ports(&parent, cluster, &server, &mut ctx).await;

    let target_port = resolve_stopped_child_port(&target_group, &mut ctx).await?;
    ctx.used_ports.insert(target_port.get());

    let origin = LaunchOrigin::Cluster {
        parent: parent.clone(),
        parent_run_id,
        route: cluster_child.route.clone(),
    };

    let launched = match (domain, target) {
        (
            HostDomain::Server,
            LaunchTarget::Auto {
                server_options: options,
            }
            | LaunchTarget::Server { options },
        ) => {
            let mut server_overrides = overrides.bind_server()?;
            ensure!(
                !server_overrides.contains_scalar("server.port"),
                "cannot override server port when launching cluster child {:?}; port is controlled by the parent node's [cluster] policy ({})",
                cluster_child.route,
                target_group.port
            );
            if target_group.port != ClusterPortPolicy::Inherit {
                server_overrides.set("server.port", target_port.get())?;
            }
            if target_group.override_auth
                && let Some(parent_api_url) = parent_auth_api_url.as_deref()
            {
                if server_overrides.contains_scalar("authlib-injector.apiUrl") {
                    sender
                        .send(LaunchEvent::Warning(LaunchWarning::ClusterAuthOverridden {
                            route: cluster_child.route.clone(),
                            parent_api_url: parent_api_url.to_owned(),
                        }))
                        .await?;
                } else {
                    server_overrides.set("authlib-injector.apiUrl", parent_api_url)?;
                }
            }
            launch_server_workspace(
                ServerWorkspaceLaunch {
                    server: server.clone(),
                    options,
                    auth,
                    overrides: server_overrides,
                    launch_request_id,
                    no_cluster,
                    origin,
                    cluster_port_check: Some((target_group.port, target_port)),
                },
                backend_config,
                sender,
            )
            .await?
        }
        (HostDomain::Node, LaunchTarget::Auto { server_options }) => {
            reject_server_only_options_on_node(&server_options)?;
            launch_cluster_child_node(
                &server,
                &cluster_child.route,
                target_group.port,
                target_port,
                target_group.override_auth,
                parent_auth_api_url.as_deref(),
                &mut overrides,
                auth,
                launch_request_id,
                no_cluster,
                origin,
                &mut ctx,
                backend_config,
                sender,
            )
            .await?
        }
        (HostDomain::Node, LaunchTarget::Node) => {
            launch_cluster_child_node(
                &server,
                &cluster_child.route,
                target_group.port,
                target_port,
                target_group.override_auth,
                parent_auth_api_url.as_deref(),
                &mut overrides,
                auth,
                launch_request_id,
                no_cluster,
                origin,
                &mut ctx,
                backend_config,
                sender,
            )
            .await?
        }
        (HostDomain::Server, LaunchTarget::Node)
        | (HostDomain::Node, LaunchTarget::Server { .. }) => {
            unreachable!("resolve_host_domain enforces expected_domain")
        }
    };

    sender
        .send(LaunchEvent::Progress {
            message: format!("Synchronizing parent node routes for {}", cluster_child.route),
            bytes: None,
        })
        .await?;
    match reload_node(parent.clone(), true, backend_config).await {
        Ok(reloaded) => {
            for issue in reloaded.issues {
                let matches_target = issue.target.as_deref() == Some(server.as_path())
                    || target_group
                        .bindings
                        .iter()
                        .any(|binding| binding.route == issue.route);
                if matches_target {
                    sender.send(LaunchEvent::ClusterIssue(issue)).await?;
                }
            }
            if reloaded.proxy_running && !reloaded.reloaded_proxy {
                sender
                    .send(LaunchEvent::ClusterIssue(ClusterIssue {
                        parent,
                        route: cluster_child.route,
                        target: Some(server),
                        message: "child started, but parent Velocity node did not accept `velocity reload`; run `reload` on the parent node".to_owned(),
                    }))
                    .await?;
            }
        }
        Err(error) => {
            sender
                .send(LaunchEvent::ClusterIssue(ClusterIssue {
                    parent,
                    route: cluster_child.route,
                    target: Some(server),
                    message: format!(
                        "child started, but synchronizing parent node routes failed ({error:#}); run `reload` on the parent node"
                    ),
                }))
                .await?;
        }
    }

    sender.send(LaunchEvent::Launched(launched)).await?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn launch_cluster_child_node(
    server: &Path,
    route: &str,
    port_policy: ClusterPortPolicy,
    target_port: NonZeroU16,
    override_auth: bool,
    parent_auth_api_url: Option<&str>,
    overrides: &mut LaunchOverrides,
    auth: AuthLaunchOptions,
    launch_request_id: String,
    no_cluster: bool,
    origin: LaunchOrigin,
    ctx: &mut ClusterLaunchCtx,
    backend_config: &BackendConfig,
    sender: &StreamSender<LaunchEvent>,
) -> Result<Launched> {
    let bound = overrides.bind_node()?;
    ensure!(
        !bound.contains_scalar("proxy.port"),
        "cannot override proxy port when launching cluster child {route:?}; port is controlled by the parent node's [cluster] policy ({port_policy})"
    );
    if port_policy != ClusterPortPolicy::Inherit {
        overrides.shortcuts.push(ShortcutOverride {
            key: "proxy.port".to_owned(),
            value: target_port.to_string(),
        });
    }
    if override_auth && let Some(parent_api_url) = parent_auth_api_url {
        if bound.contains_scalar("authlib-injector.apiUrl") {
            sender
                .send(LaunchEvent::Warning(LaunchWarning::ClusterAuthOverridden {
                    route: route.to_owned(),
                    parent_api_url: parent_api_url.to_owned(),
                }))
                .await?;
        } else {
            overrides.shortcuts.push(ShortcutOverride {
                key: "authlib-injector.apiUrl".to_owned(),
                value: parent_api_url.to_owned(),
            });
        }
    }
    ctx.ancestors.push(server.to_path_buf());
    let outcome = launch_node_inner(
        NodeLaunchRequest {
            server: server.to_path_buf(),
            overrides: overrides.clone(),
            auth,
            launch_request_id,
            no_cluster,
            origin,
            assigned_port: Some(target_port),
            require_known_port: port_policy == ClusterPortPolicy::Inherit,
            is_top_level: true,
        },
        ctx,
        backend_config,
        Some(sender),
    )
    .await;
    ctx.ancestors.pop();
    Ok(outcome?.launched)
}

fn build_target_child_group(
    parent: &Path,
    cluster: &ClusterConfig,
    route: &str,
    target: &Path,
    domain: HostDomain,
) -> Result<ManagedChildGroup> {
    let mut group: Option<ManagedChildGroup> = None;
    let mut matched_requested_route = false;

    for (key, entry) in &cluster.servers {
        let ClusterServerEntry::Managed(managed) = entry else {
            continue;
        };
        let raw_path = resolve_child_path(parent, &managed.path);
        let Ok(canonical) = std::fs::canonicalize(&raw_path) else {
            continue;
        };
        if canonical != target {
            continue;
        }
        if key.eq_ignore_ascii_case(route) {
            matched_requested_route = true;
        }
        if let Some(existing) = &mut group {
            existing.push_binding(cluster, key, managed)?;
        } else {
            group = Some(ManagedChildGroup::new(
                canonical, domain, cluster, key, managed,
            ));
        }
    }

    ensure!(
        matched_requested_route,
        "cluster route {route:?} in {} no longer points to {}",
        parent.display(),
        target.display()
    );
    group.context("missing matched cluster child group")
}

async fn reserve_running_sibling_ports(
    parent: &Path,
    cluster: &ClusterConfig,
    exclude_target: &Path,
    ctx: &mut ClusterLaunchCtx,
) {
    let mut inspected = HashSet::new();
    for entry in cluster.servers.values() {
        let ClusterServerEntry::Managed(managed) = entry else {
            continue;
        };
        let raw_path = resolve_child_path(parent, &managed.path);
        let Ok(canonical) = std::fs::canonicalize(&raw_path) else {
            continue;
        };
        if canonical == exclude_target || !inspected.insert(canonical.clone()) {
            continue;
        }
        let Ok(kind) = workspace::kind(&canonical) else {
            continue;
        };
        let domain = match kind {
            Kind::Server => HostDomain::Server,
            Kind::Node => HostDomain::Node,
            Kind::Remote => continue,
        };
        if let Ok(FullStatusOutput::Managed(full)) = shim::full_status(FullStatusInput {
            server: canonical,
            expected_domain: Some(domain),
        })
        .await
            && matches!(full.snapshot.state, State::Running { .. })
            && let Some(port) = port::extract_planned_port(&full)
        {
            ctx.used_ports.insert(port.get());
        }
    }
}

/// Single-layer Velocity Node reload (`node.reload`).
///
/// Reconciles only direct `[cluster.servers]` children (never cascades `reload` to already-running
/// child Velocity nodes), updates `velocity.toml` + `.mcpm/cluster-routes.json`, refreshes
/// `.mcpm/run/cluster-state.json` when the proxy is active, and delivers `velocity reload`
/// to `stdin` when the proxy is currently `State::Running`.
pub(crate) async fn reload_node(
    server: PathBuf,
    no_start: bool,
    backend_config: &BackendConfig,
) -> Result<ReloadOutput> {
    let root = std::fs::canonicalize(&server).context("failed to resolve workspace root")?;
    workspace::resolve_host_domain(&root, Some(HostDomain::Node))?;
    workspace::require_current_node(&root)?;

    let root_for_read = root.clone();
    let (snapshot, working_dir) = tokio::task::spawn_blocking(move || {
        read_node_snapshot_and_working_dir(&root_for_read, &NodeOverrides::default())
    })
    .await
    .context("node configuration read task panicked")??;

    let status = shim::full_status(FullStatusInput {
        server: root.clone(),
        expected_domain: Some(HostDomain::Node),
    })
    .await?;

    let (proxy_running, active_run_id, running_port) = match &status {
        FullStatusOutput::Managed(full) => match &full.snapshot.state {
            State::Running { .. } => {
                let active = full
                    .live
                    .is_some()
                    .then(|| full.snapshot.reference.run_id.clone());
                let port = port::extract_planned_port(full);
                (true, active, port)
            }
            State::Exited { .. } => (false, None, None),
            State::Stopping { .. } | State::Killing | State::Restarting { .. } => {
                bail!(
                    "Velocity node {} is currently {}; wait until it is running or exited before reloading",
                    root.display(),
                    full.snapshot.state.label().to_ascii_lowercase()
                );
            }
        },
        FullStatusOutput::NoManagedRun { .. } => (false, None, None),
    };

    let Some(cluster) = snapshot.config.cluster.as_ref() else {
        ensure!(
            proxy_running,
            "Velocity node is not running; cannot deliver `velocity reload`"
        );
        let run_id = active_run_id
            .as_deref()
            .context("running Velocity node is missing an active run id")?;
        let delivered = send_velocity_reload(&root, run_id).await?;
        ensure!(
            delivered,
            "Velocity node exited before `velocity reload` could be delivered"
        );
        return Ok(ReloadOutput {
            server: root,
            cluster_configured: false,
            proxy_running: true,
            reloaded_proxy: true,
            routes: Vec::new(),
            issues: Vec::new(),
        });
    };

    let initial_template_bind =
        preflight_velocity_toml_bind_port(&working_dir, &snapshot.config.entry).await?;

    let mut ctx = ClusterLaunchCtx::new(root.clone());
    if let Some(port) = running_port {
        ctx.used_ports.insert(port.get());
    } else {
        reserve_static_node_self_port(&snapshot, &working_dir, initial_template_bind, &mut ctx)?;
    }

    let previous_state = match active_run_id.as_deref() {
        Some(run_id) => cluster_state::read_for_workspace(&root, run_id)?,
        None => None,
    };
    let previous_owned_runs = extract_previous_owned_runs(previous_state.as_ref());
    let effective_auth_api_url =
        resolve_parent_auth_api_url_from_state(previous_state.as_ref(), &snapshot);
    let default_mirrors = MirrorOverrides::default();

    let reconciled = reconcile_direct_children(
        &root,
        cluster,
        &mut ctx,
        ReconcileOptions {
            no_start,
            parent_run_id: active_run_id.as_deref(),
            previous_owned_runs: &previous_owned_runs,
            parent_auth_api_url: effective_auth_api_url.as_deref(),
            mirror_overrides: &default_mirrors,
        },
        backend_config,
        None,
    )
    .await?;

    let root_sync = root.clone();
    let working_dir_sync = working_dir.clone();
    let entry_sync = snapshot.config.entry.clone();
    let declared_sync = reconciled.declared_keys;
    let ready_sync = reconciled.ready_servers;
    let try_sync = cluster.try_order.clone();
    tokio::task::spawn_blocking(move || {
        velocity_toml::sync_velocity_toml(
            &root_sync,
            &working_dir_sync,
            &entry_sync,
            &declared_sync,
            &ready_sync,
            try_sync.as_deref(),
        )
    })
    .await
    .context("velocity.toml synchronization task panicked")??;

    if let Some(run_id) = active_run_id.as_deref() {
        let state = ClusterRunState::new(
            run_id.to_owned(),
            reconciled.child_stops,
            effective_auth_api_url,
        );
        cluster_state::write(&root, &state)?;
    }

    let reloaded_proxy = if proxy_running {
        let run_id = active_run_id
            .as_deref()
            .context("running Velocity node is missing an active run id")?;
        send_velocity_reload(&root, run_id).await?
    } else {
        false
    };

    Ok(ReloadOutput {
        server: root,
        cluster_configured: true,
        proxy_running,
        reloaded_proxy,
        routes: reconciled.routes,
        issues: reconciled.issues,
    })
}

/// Transport output of `node.reload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReloadOutput {
    /// Canonical path of the reloaded Velocity Node workspace.
    pub server: PathBuf,
    /// `true` when `node.toml` declares `[cluster]`.
    pub cluster_configured: bool,
    /// `true` when the Velocity proxy was `State::Running` during reload.
    pub proxy_running: bool,
    /// `true` when `velocity reload` was accepted by the running proxy's stdin.
    pub reloaded_proxy: bool,
    /// Per-route reconciliation outcomes in lexicographic route order.
    #[serde(default)]
    pub routes: Vec<ReloadRouteOutcome>,
    /// Non-fatal child-level issues encountered while reconciling direct children.
    #[serde(default)]
    pub issues: Vec<ClusterIssue>,
}

/// Outcome summary for one declared `[cluster.servers]` route during `node.reload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReloadRouteOutcome {
    pub route: String,
    /// Final `host:port` written to `velocity.toml` when ready (`None` if skipped or failed).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    pub action: ReloadRouteAction,
}

/// Action taken for one `[cluster.servers]` route during `node.reload`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReloadRouteAction {
    /// Unmanaged external endpoint written directly to `velocity.toml`.
    External,
    /// Already-running managed child reused on its deterministic `planned_port`.
    Reused {
        target: PathBuf,
        domain: HostDomain,
        port: NonZeroU16,
    },
    /// Stopped managed child started on its allocated or configured port.
    Started {
        target: PathBuf,
        domain: HostDomain,
        port: NonZeroU16,
        run_id: String,
    },
    /// Stopped managed child skipped due to `autoStart = false` or `--no-start`.
    Skipped {
        target: PathBuf,
        domain: HostDomain,
    },
    /// Managed child failed gate checks or startup (details reported in `issues`).
    Failed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<PathBuf>,
    },
}

struct NodeLaunchRequest {
    server: PathBuf,
    overrides: LaunchOverrides,
    auth: AuthLaunchOptions,
    launch_request_id: String,
    no_cluster: bool,
    origin: LaunchOrigin,
    assigned_port: Option<NonZeroU16>,
    require_known_port: bool,
    is_top_level: bool,
}

struct ClusterLaunchOutcome {
    launched: Launched,
    issues: Vec<ClusterIssue>,
}

fn launch_node_inner<'a>(
    req: NodeLaunchRequest,
    ctx: &'a mut ClusterLaunchCtx,
    backend_config: &'a BackendConfig,
    sender: Option<&'a StreamSender<LaunchEvent>>,
) -> Pin<Box<dyn Future<Output = Result<ClusterLaunchOutcome>> + Send + 'a>> {
    Box::pin(async move {
        let root = std::fs::canonicalize(&req.server).context("failed to resolve workspace root")?;
        workspace::require_current_node(&root)?;

        let node_overrides = req.overrides.bind_node()?;
        let root_read = root.clone();
        let overrides_read = node_overrides.clone();
        let (snapshot, working_dir) = tokio::task::spawn_blocking(move || {
            read_node_snapshot_and_working_dir(&root_read, &overrides_read)
        })
        .await
        .context("node configuration read task panicked")??;

        let cluster = (!req.no_cluster)
            .then_some(snapshot.config.cluster.as_ref())
            .flatten();

        // Zero-side-effect inactive gate before touching any child or velocity.toml.
        if cluster.is_some() || !req.is_top_level {
            shim::ensure_inactive_readonly(&root)?;
        }

        let self_port = port::resolve_node_self_port(&snapshot.config, &working_dir)?;
        if let Some(expected) = req.assigned_port {
            ensure!(
                self_port == ConfiguredPort::Port(expected),
                "child Velocity node {} proxy CLI arguments conflict with assigned cluster port {expected}",
                root.display()
            );
            ctx.used_ports.insert(expected.get());
        } else if req.require_known_port {
            let ConfiguredPort::Port(port) = self_port else {
                bail!(
                    "cannot launch child Velocity node {} with port = \"inherit\": listening port is missing or ambiguous",
                    root.display()
                );
            };
            ctx.used_ports.insert(port.get());
        } else if let ConfiguredPort::Port(port) = self_port {
            ctx.used_ports.insert(port.get());
        }

        let Some(cluster) = cluster else {
            let parent_auth_api_url = snapshot
                .config
                .authlib_injector
                .as_ref()
                .map(|auth| auth.api_url.clone());
            let record_cluster_state =
                snapshot.config.cluster.is_some() || parent_auth_api_url.is_some();
            let prepared = prepare_node_launch(
                root.clone(),
                &node_overrides,
                &req.auth,
                backend_config,
                req.launch_request_id,
                None,
                req.origin,
                req.is_top_level.then_some(sender).flatten(),
            )
            .await?;
            if req.is_top_level
                && let Some(sender) = sender
            {
                sender.send(LaunchEvent::Starting).await?;
            }
            let launched = shim::spawn_prepared(prepared, backend_config).await?;
            if record_cluster_state
                && cluster_state::read_for_workspace(&root, &launched.reference.run_id)?.is_none()
            {
                let state = ClusterRunState::new(
                    launched.reference.run_id.clone(),
                    Vec::new(),
                    parent_auth_api_url,
                );
                cluster_state::write(&root, &state)?;
            }
            return Ok(ClusterLaunchOutcome {
                launched,
                issues: Vec::new(),
            });
        };

        // Zero-side-effect preflight of download/mirror config and authlib-injector before
        // starting any child, writing velocity.toml, or writing cluster-state.json.
        let _ = backend_config.download_config(&req.auth.mirror_overrides)?;
        node_config::preflight_auth(
            &root,
            &working_dir,
            &snapshot.config,
            req.auth.auth_jar_policy,
        )?;

        // Preflight velocity.toml (or JAR default template) before starting any child so invalid
        // entries fail with zero side effects and first-boot default bind ports are reserved.
        let initial_template_bind =
            preflight_velocity_toml_bind_port(&working_dir, &snapshot.config.entry).await?;
        if self_port == ConfiguredPort::Missing
            && let Some(port) = initial_template_bind
        {
            ctx.used_ports.insert(port.get());
        }

        let run_id_self = uuid::Uuid::new_v4().to_string();
        let parent_auth_api_url = snapshot
            .config
            .authlib_injector
            .as_ref()
            .map(|auth| auth.api_url.clone());
        let empty_owned = HashMap::new();
        let reconciled = reconcile_direct_children(
            &root,
            cluster,
            ctx,
            ReconcileOptions {
                no_start: false,
                parent_run_id: Some(&run_id_self),
                previous_owned_runs: &empty_owned,
                parent_auth_api_url: parent_auth_api_url.as_deref(),
                mirror_overrides: &req.auth.mirror_overrides,
            },
            backend_config,
            sender,
        )
        .await?;

        let root_sync = root.clone();
        let working_dir_sync = working_dir.clone();
        let entry_sync = snapshot.config.entry.clone();
        let declared_sync = reconciled.declared_keys;
        let ready_sync = reconciled.ready_servers;
        let try_sync = cluster.try_order.clone();
        tokio::task::spawn_blocking(move || {
            velocity_toml::sync_velocity_toml(
                &root_sync,
                &working_dir_sync,
                &entry_sync,
                &declared_sync,
                &ready_sync,
                try_sync.as_deref(),
            )
        })
        .await
        .context("velocity.toml synchronization task panicked")??;

        let run_state = ClusterRunState::new(
            run_id_self.clone(),
            reconciled.child_stops,
            parent_auth_api_url,
        );
        cluster_state::write(&root, &run_state)?;

        let prepared = prepare_node_launch(
            root,
            &node_overrides,
            &req.auth,
            backend_config,
            req.launch_request_id,
            Some(run_id_self),
            req.origin,
            req.is_top_level.then_some(sender).flatten(),
        )
        .await?;
        if req.is_top_level
            && let Some(sender) = sender
        {
            sender.send(LaunchEvent::Starting).await?;
        }
        let launched = shim::spawn_prepared(prepared, backend_config).await?;
        Ok(ClusterLaunchOutcome {
            launched,
            issues: reconciled.issues,
        })
    })
}

struct ReconcileOptions<'a> {
    no_start: bool,
    parent_run_id: Option<&'a str>,
    previous_owned_runs: &'a HashMap<PathBuf, String>,
    parent_auth_api_url: Option<&'a str>,
    mirror_overrides: &'a MirrorOverrides,
}

struct ReconcileResult {
    declared_keys: BTreeSet<String>,
    ready_servers: BTreeMap<String, String>,
    child_stops: Vec<ManagedChildStop>,
    routes: Vec<ReloadRouteOutcome>,
    issues: Vec<ClusterIssue>,
}

struct ManagedRouteBinding {
    route: String,
    host: String,
    auto_start: bool,
}

struct ManagedChildGroup {
    canonical_path: PathBuf,
    domain: HostDomain,
    port: ClusterPortPolicy,
    override_auth: bool,
    on_stop: OnStopPolicy,
    port_range: Option<PortSet>,
    bindings: Vec<ManagedRouteBinding>,
}

impl ManagedChildGroup {
    fn new(
        canonical_path: PathBuf,
        domain: HostDomain,
        cluster: &ClusterConfig,
        route: &str,
        managed: &ManagedClusterServer,
    ) -> Self {
        Self {
            canonical_path,
            domain,
            port: managed.port,
            override_auth: cluster.effective_override_auth(managed),
            on_stop: cluster.effective_on_stop(managed),
            port_range: cluster.effective_port_range(managed).cloned(),
            bindings: vec![ManagedRouteBinding {
                route: route.to_owned(),
                host: cluster.effective_host(managed).to_owned(),
                auto_start: cluster.effective_auto_start(managed),
            }],
        }
    }

    fn push_binding(
        &mut self,
        cluster: &ClusterConfig,
        route: &str,
        managed: &ManagedClusterServer,
    ) -> Result<()> {
        let override_auth = cluster.effective_override_auth(managed);
        let on_stop = cluster.effective_on_stop(managed);
        let port_range = cluster.effective_port_range(managed);
        ensure!(
            self.port == managed.port,
            "cluster routes {:?} and {:?} point to the same workspace {} with conflicting port policies ({} vs {})",
            self.primary_route(),
            route,
            self.canonical_path.display(),
            self.port,
            managed.port
        );
        ensure!(
            self.override_auth == override_auth,
            "cluster routes {:?} and {:?} point to the same workspace {} with conflicting overrideAuth policies ({} vs {})",
            self.primary_route(),
            route,
            self.canonical_path.display(),
            self.override_auth,
            override_auth
        );
        ensure!(
            self.on_stop == on_stop,
            "cluster routes {:?} and {:?} point to the same workspace {} with conflicting onStop policies ({} vs {})",
            self.primary_route(),
            route,
            self.canonical_path.display(),
            self.on_stop,
            on_stop
        );
        if managed.port == ClusterPortPolicy::Auto {
            ensure!(
                self.port_range.as_ref() == port_range,
                "cluster routes {:?} and {:?} point to the same workspace {} with conflicting portRange policies",
                self.primary_route(),
                route,
                self.canonical_path.display()
            );
        }
        self.bindings.push(ManagedRouteBinding {
            route: route.to_owned(),
            host: cluster.effective_host(managed).to_owned(),
            auto_start: cluster.effective_auto_start(managed),
        });
        Ok(())
    }

    fn primary_route(&self) -> &str {
        &self.bindings[0].route
    }

    fn route_names(&self) -> Vec<String> {
        self.bindings
            .iter()
            .map(|binding| binding.route.clone())
            .collect()
    }

    fn any_auto_start(&self) -> bool {
        self.bindings.iter().any(|binding| binding.auto_start)
    }

    fn priority_key(&self) -> (u8, &str) {
        let tier = match (self.domain, self.port) {
            (HostDomain::Server, ClusterPortPolicy::Fixed(_) | ClusterPortPolicy::Inherit) => 0,
            (HostDomain::Node, ClusterPortPolicy::Fixed(_) | ClusterPortPolicy::Inherit) => 1,
            (HostDomain::Node, ClusterPortPolicy::Auto) => 2,
            (HostDomain::Server, ClusterPortPolicy::Auto) => 3,
        };
        (tier, self.primary_route())
    }
}

async fn reconcile_direct_children(
    root: &Path,
    cluster: &ClusterConfig,
    ctx: &mut ClusterLaunchCtx,
    options: ReconcileOptions<'_>,
    backend_config: &BackendConfig,
    sender: Option<&StreamSender<LaunchEvent>>,
) -> Result<ReconcileResult> {
    let mut declared_keys = BTreeSet::new();
    let mut ready_servers = BTreeMap::new();
    let mut child_stops = Vec::new();
    let mut routes = Vec::new();
    let mut issues = Vec::new();
    let mut group_map: HashMap<PathBuf, ManagedChildGroup> = HashMap::new();

    for (route, entry) in &cluster.servers {
        declared_keys.insert(route.clone());
        match entry {
            ClusterServerEntry::External(external) => {
                ready_servers.insert(route.clone(), external.address.clone());
                routes.push(ReloadRouteOutcome {
                    route: route.clone(),
                    address: Some(external.address.clone()),
                    action: ReloadRouteAction::External,
                });
            }
            ClusterServerEntry::Managed(managed) => {
                let raw_path = resolve_child_path(root, &managed.path);
                let canonical = match std::fs::canonicalize(&raw_path) {
                    Ok(path) => path,
                    Err(error) => {
                        record_issue(
                            &mut issues,
                            sender,
                            ClusterIssue {
                                parent: root.to_path_buf(),
                                route: route.clone(),
                                target: Some(raw_path.clone()),
                                message: format!(
                                    "failed to resolve child workspace path {}: {error}",
                                    raw_path.display()
                                ),
                            },
                        )
                        .await?;
                        routes.push(ReloadRouteOutcome {
                            route: route.clone(),
                            address: None,
                            action: ReloadRouteAction::Failed {
                                target: Some(raw_path),
                            },
                        });
                        continue;
                    }
                };

                let kind = match workspace::kind(&canonical) {
                    Ok(kind) => kind,
                    Err(error) => {
                        record_issue(
                            &mut issues,
                            sender,
                            ClusterIssue {
                                parent: root.to_path_buf(),
                                route: route.clone(),
                                target: Some(canonical.clone()),
                                message: format!("{error:#}"),
                            },
                        )
                        .await?;
                        routes.push(ReloadRouteOutcome {
                            route: route.clone(),
                            address: None,
                            action: ReloadRouteAction::Failed {
                                target: Some(canonical),
                            },
                        });
                        continue;
                    }
                };

                let domain = match kind {
                    Kind::Server => HostDomain::Server,
                    Kind::Node => HostDomain::Node,
                    Kind::Remote => {
                        return Err(WorkspaceError::RemoteTargetNotLocal {
                            path: canonical,
                            expected: None,
                        }
                        .into());
                    }
                };

                if let Err(error) = workspace::require_current_for_domain(&canonical, domain) {
                    record_issue(
                        &mut issues,
                        sender,
                        ClusterIssue {
                            parent: root.to_path_buf(),
                            route: route.clone(),
                            target: Some(canonical.clone()),
                            message: format!("{error:#}"),
                        },
                    )
                    .await?;
                    routes.push(ReloadRouteOutcome {
                        route: route.clone(),
                        address: None,
                        action: ReloadRouteAction::Failed {
                            target: Some(canonical),
                        },
                    });
                    continue;
                }

                if let Some(existing) = group_map.get_mut(&canonical) {
                    existing.push_binding(cluster, route, managed)?;
                } else {
                    group_map.insert(
                        canonical.clone(),
                        ManagedChildGroup::new(canonical, domain, cluster, route, managed),
                    );
                }
            }
        }
    }

    let mut groups: Vec<ManagedChildGroup> = group_map.into_values().collect();
    groups.sort_by(|left, right| {
        left.priority_key()
            .cmp(&right.priority_key())
            .then_with(|| left.canonical_path.cmp(&right.canonical_path))
    });

    // Reserve ports of already-running direct children before allocating any `auto` port so a
    // child that is still booting (not yet bound in OS TcpListeners) cannot be collided with.
    for group in &groups {
        if let Ok(FullStatusOutput::Managed(full)) = shim::full_status(FullStatusInput {
            server: group.canonical_path.clone(),
            expected_domain: Some(group.domain),
        })
        .await
            && matches!(full.snapshot.state, State::Running { .. })
            && let Some(port) = port::extract_planned_port(&full)
        {
            ctx.used_ports.insert(port.get());
        }
    }

    for group in groups {
        if ctx.ancestors.contains(&group.canonical_path) {
            record_group_failure(
                root,
                &group,
                format!(
                    "cluster cycle detected: target {} is already an active ancestor in this launch chain",
                    group.canonical_path.display()
                ),
                &mut issues,
                &mut routes,
                sender,
            )
            .await?;
            continue;
        }

        let status = match shim::full_status(FullStatusInput {
            server: group.canonical_path.clone(),
            expected_domain: Some(group.domain),
        })
        .await
        .and_then(port::evaluate_child_gate)
        {
            Ok(gate) => gate,
            Err(error) => {
                record_group_failure(
                    root,
                    &group,
                    format!("{error:#}"),
                    &mut issues,
                    &mut routes,
                    sender,
                )
                .await?;
                continue;
            }
        };

        match status {
            ChildRuntimeGate::Running {
                port,
                run_id,
                origin,
            } => {
                ctx.used_ports.insert(port.get());
                if group.domain == HostDomain::Node {
                    let check_path = group.canonical_path.clone();
                    let check_ancestors = ctx.ancestors.clone();
                    let cycle_result = tokio::task::spawn_blocking(move || {
                        check_running_node_cycle(&check_path, &check_ancestors)
                    })
                    .await
                    .context("running child cycle check task panicked")?;
                    if let Err(error) = cycle_result {
                        record_group_failure(
                            root,
                            &group,
                            format!("{error:#}"),
                            &mut issues,
                            &mut routes,
                            sender,
                        )
                        .await?;
                        continue;
                    }
                }
                if let ClusterPortPolicy::Fixed(expected) = group.port
                    && port != expected
                {
                    record_group_failure(
                        root,
                        &group,
                        format!(
                            "configured fixed port {expected} does not match already-running child port {port}"
                        ),
                        &mut issues,
                        &mut routes,
                        sender,
                    )
                    .await?;
                    continue;
                }

                for binding in &group.bindings {
                    let address = format_host_port(&binding.host, port);
                    ready_servers.insert(binding.route.clone(), address.clone());
                    routes.push(ReloadRouteOutcome {
                        route: binding.route.clone(),
                        address: Some(address),
                        action: ReloadRouteAction::Reused {
                            target: group.canonical_path.clone(),
                            domain: group.domain,
                            port,
                        },
                    });
                }

                let action = match group.on_stop {
                    OnStopPolicy::Keep => ChildStopAction::Keep,
                    OnStopPolicy::Always => ChildStopAction::Always,
                    OnStopPolicy::Owned => {
                        let owned_by_parent = options
                            .previous_owned_runs
                            .get(&group.canonical_path)
                            .is_some_and(|previous| previous == &run_id)
                            || options.parent_run_id.is_some_and(|parent_run_id| {
                                matches!(
                                    &origin,
                                    LaunchOrigin::Cluster {
                                        parent,
                                        parent_run_id: origin_parent_run_id,
                                        ..
                                    } if parent == root
                                        && origin_parent_run_id.as_deref() == Some(parent_run_id)
                                )
                            });
                        if owned_by_parent {
                            ChildStopAction::Owned {
                                spawned_run_id: run_id,
                            }
                        } else {
                            ChildStopAction::Keep
                        }
                    }
                };
                let child_routes = group.route_names();
                child_stops.push(ManagedChildStop {
                    path: group.canonical_path,
                    routes: child_routes,
                    action,
                });
            }
            ChildRuntimeGate::Stopped => {
                if options.no_start || !group.any_auto_start() {
                    for binding in &group.bindings {
                        routes.push(ReloadRouteOutcome {
                            route: binding.route.clone(),
                            address: None,
                            action: ReloadRouteAction::Skipped {
                                target: group.canonical_path.clone(),
                                domain: group.domain,
                            },
                        });
                    }
                    let action = match group.on_stop {
                        OnStopPolicy::Always => ChildStopAction::Always,
                        OnStopPolicy::Keep | OnStopPolicy::Owned => ChildStopAction::Keep,
                    };
                    let child_routes = group.route_names();
                    child_stops.push(ManagedChildStop {
                        path: group.canonical_path,
                        routes: child_routes,
                        action,
                    });
                    continue;
                }

                let target_port = match resolve_stopped_child_port(&group, ctx).await {
                    Ok(port) => port,
                    Err(error) => {
                        record_group_failure(
                            root,
                            &group,
                            format!("{error:#}"),
                            &mut issues,
                            &mut routes,
                            sender,
                        )
                        .await?;
                        continue;
                    }
                };

                ctx.used_ports.insert(target_port.get());

                if let Some(sender) = sender {
                    sender
                        .send(LaunchEvent::Progress {
                            message: format!(
                                "Starting cluster {} {} on port {target_port}",
                                group.domain.short_name(),
                                group.primary_route()
                            ),
                            bytes: None,
                        })
                        .await?;
                }

                let child_origin = LaunchOrigin::Cluster {
                    parent: root.to_path_buf(),
                    parent_run_id: options.parent_run_id.map(str::to_owned),
                    route: group.primary_route().to_owned(),
                };

                let child_auth_api_url = group
                    .override_auth
                    .then_some(options.parent_auth_api_url)
                    .flatten();

                let spawn_result = match group.domain {
                    HostDomain::Server => spawn_cluster_child_server(
                        &group.canonical_path,
                        group.port,
                        target_port,
                        child_auth_api_url,
                        options.mirror_overrides,
                        child_origin,
                        backend_config,
                    )
                    .await
                    .map(|launched| ClusterLaunchOutcome {
                        launched,
                        issues: Vec::new(),
                    }),
                    HostDomain::Node => {
                        let mut shortcuts = Vec::new();
                        if group.port != ClusterPortPolicy::Inherit {
                            shortcuts.push(ShortcutOverride {
                                key: "proxy.port".to_owned(),
                                value: target_port.to_string(),
                            });
                        }
                        if let Some(api_url) = child_auth_api_url {
                            shortcuts.push(ShortcutOverride {
                                key: "authlib-injector.apiUrl".to_owned(),
                                value: api_url.to_owned(),
                            });
                        }
                        let overrides = LaunchOverrides {
                            shortcuts,
                            ..Default::default()
                        };
                        let child_req = NodeLaunchRequest {
                            server: group.canonical_path.clone(),
                            overrides,
                            auth: AuthLaunchOptions {
                                auth_jar_policy: None,
                                mirror_overrides: options.mirror_overrides.clone(),
                            },
                            launch_request_id: uuid::Uuid::new_v4().to_string(),
                            no_cluster: false,
                            origin: child_origin,
                            assigned_port: (group.port != ClusterPortPolicy::Inherit)
                                .then_some(target_port),
                            require_known_port: group.port == ClusterPortPolicy::Inherit,
                            is_top_level: false,
                        };
                        ctx.ancestors.push(group.canonical_path.clone());
                        let result =
                            launch_node_inner(child_req, ctx, backend_config, sender).await;
                        ctx.ancestors.pop();
                        result
                    }
                };

                match spawn_result {
                    Ok(outcome) => {
                        issues.extend(outcome.issues);
                        let run_id = outcome.launched.reference.run_id;
                        for binding in &group.bindings {
                            let address = format_host_port(&binding.host, target_port);
                            ready_servers.insert(binding.route.clone(), address.clone());
                            routes.push(ReloadRouteOutcome {
                                route: binding.route.clone(),
                                address: Some(address),
                                action: ReloadRouteAction::Started {
                                    target: group.canonical_path.clone(),
                                    domain: group.domain,
                                    port: target_port,
                                    run_id: run_id.clone(),
                                },
                            });
                        }
                        let action = match group.on_stop {
                            OnStopPolicy::Keep => ChildStopAction::Keep,
                            OnStopPolicy::Owned => ChildStopAction::Owned {
                                spawned_run_id: run_id,
                            },
                            OnStopPolicy::Always => ChildStopAction::Always,
                        };
                        let child_routes = group.route_names();
                        child_stops.push(ManagedChildStop {
                            path: group.canonical_path,
                            routes: child_routes,
                            action,
                        });
                    }
                    Err(error) => {
                        record_group_failure(
                            root,
                            &group,
                            format!("{error:#}"),
                            &mut issues,
                            &mut routes,
                            sender,
                        )
                        .await?;
                    }
                }
            }
        }
    }

    routes.sort_by(|left, right| left.route.cmp(&right.route));

    Ok(ReconcileResult {
        declared_keys,
        ready_servers,
        child_stops,
        routes,
        issues,
    })
}

async fn resolve_stopped_child_port(
    group: &ManagedChildGroup,
    ctx: &mut ClusterLaunchCtx,
) -> Result<NonZeroU16> {
    match group.port {
        ClusterPortPolicy::Auto => {
            let range = group
                .port_range
                .as_ref()
                .context("port = \"auto\" requires a non-empty portRange")?;
            ctx.pick_auto(range).await
        }
        ClusterPortPolicy::Fixed(port) => {
            ctx.ensure_available(port, group.primary_route()).await?;
            Ok(port)
        }
        ClusterPortPolicy::Inherit => {
            let path = group.canonical_path.clone();
            let domain = group.domain;
            let port = tokio::task::spawn_blocking(move || {
                port::read_static_configured_port(&path, domain)
            })
            .await
            .context("static child port inspection task panicked")??;
            ctx.ensure_available(port, group.primary_route()).await?;
            Ok(port)
        }
    }
}

async fn spawn_cluster_child_server(
    root: &Path,
    policy: ClusterPortPolicy,
    target_port: NonZeroU16,
    auth_api_url: Option<&str>,
    mirror_overrides: &MirrorOverrides,
    origin: LaunchOrigin,
    backend_config: &BackendConfig,
) -> Result<Launched> {
    let mut overrides = ServerOverrides::default();
    if policy != ClusterPortPolicy::Inherit {
        overrides.set("server.port", target_port.get())?;
    }
    if let Some(api_url) = auth_api_url {
        overrides.set("authlib-injector.apiUrl", api_url)?;
    }
    let download_config = backend_config.download_config(mirror_overrides)?;
    let prepared = server_launch::prepare_launch_with_defaults(
        root,
        &overrides,
        None,
        &backend_config.server.java,
        || BackendConfig::build_downloader_from_config(&download_config),
        &|_| Ok(()),
    )
    .await
    .map_err(attach_executable_tip)?;

    if policy != ClusterPortPolicy::Inherit {
        ensure!(
            prepared.argument_port == ArgumentPort::Specified(target_port),
            "child server {} application extraArguments conflict with assigned cluster port {target_port}",
            root.display()
        );
    }

    let communication = backend_config.server.defaults.communication;
    if communication == Communication::Rcon {
        let settings = server_launch::rcon::Settings::from_plan(&prepared.plan)?;
        ensure!(
            settings.is_some(),
            "rcon mode requires enabled RCON and credentials in Minecraft properties"
        );
    }

    shim::spawn_prepared(
        PreparedLaunch {
            server: root.to_path_buf(),
            mode: LaunchMode::Server { communication },
            plan: prepared.plan,
            restart: prepared.restart,
            argument_port: prepared.argument_port,
            launch_request_id: uuid::Uuid::new_v4().to_string(),
            run_id: None,
            origin,
        },
        backend_config,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn prepare_node_launch(
    server: PathBuf,
    overrides: &NodeOverrides,
    auth: &AuthLaunchOptions,
    backend_config: &BackendConfig,
    launch_request_id: String,
    run_id: Option<String>,
    origin: LaunchOrigin,
    sender: Option<&StreamSender<LaunchEvent>>,
) -> Result<PreparedLaunch> {
    let download_config = backend_config.download_config(&auth.mirror_overrides)?;
    let prepared = if let Some(sender) = sender {
        let (updates, mut progress) = tokio::sync::watch::channel::<Option<ProgressUpdate>>(None);
        let observe = |event: PrepareEvent<'_>| publish_prepare_event(event, &updates, sender);
        let prepare = node_config::prepare_launch_with_defaults(
            &server,
            overrides,
            auth.auth_jar_policy,
            &backend_config.server.java,
            || BackendConfig::build_downloader_from_config(&download_config),
            &observe,
        );
        tokio::pin!(prepare);
        let prepared = loop {
            tokio::select! {
                result = &mut prepare => break result.map_err(attach_executable_tip)?,
                changed = progress.changed() => {
                    changed?;
                    let event = progress.borrow_and_update().clone();
                    if let Some((message, bytes)) = event {
                        sender
                            .send(LaunchEvent::Progress { message, bytes })
                            .await?;
                    }
                }
            }
        };
        sender.checkpoint()?;
        prepared
    } else {
        node_config::prepare_launch_with_defaults(
            &server,
            overrides,
            auth.auth_jar_policy,
            &backend_config.server.java,
            || BackendConfig::build_downloader_from_config(&download_config),
            &|_| Ok(()),
        )
        .await
        .map_err(attach_executable_tip)?
    };

    Ok(PreparedLaunch {
        server,
        mode: LaunchMode::Node,
        plan: prepared.plan,
        restart: prepared.restart,
        argument_port: prepared.argument_port,
        launch_request_id,
        run_id,
        origin,
    })
}

async fn record_issue(
    issues: &mut Vec<ClusterIssue>,
    sender: Option<&StreamSender<LaunchEvent>>,
    issue: ClusterIssue,
) -> Result<()> {
    if let Some(sender) = sender {
        sender.send(LaunchEvent::ClusterIssue(issue.clone())).await?;
    }
    issues.push(issue);
    Ok(())
}

async fn record_group_failure(
    root: &Path,
    group: &ManagedChildGroup,
    message: String,
    issues: &mut Vec<ClusterIssue>,
    routes: &mut Vec<ReloadRouteOutcome>,
    sender: Option<&StreamSender<LaunchEvent>>,
) -> Result<()> {
    for binding in &group.bindings {
        record_issue(
            issues,
            sender,
            ClusterIssue {
                parent: root.to_path_buf(),
                route: binding.route.clone(),
                target: Some(group.canonical_path.clone()),
                message: message.clone(),
            },
        )
        .await?;
        routes.push(ReloadRouteOutcome {
            route: binding.route.clone(),
            address: None,
            action: ReloadRouteAction::Failed {
                target: Some(group.canonical_path.clone()),
            },
        });
    }
    Ok(())
}

fn read_node_snapshot_and_working_dir(
    root: &Path,
    overrides: &NodeOverrides,
) -> Result<(NodeConfigSnapshot, PathBuf)> {
    let lock = WorkspaceLock::acquire_read(root)?;
    let snapshot = node_config::read_snapshot_locked(root, &lock, overrides)?;
    let working_dir = std::fs::canonicalize(
        root.join(
            snapshot
                .config
                .process
                .working_directory
                .as_deref()
                .unwrap_or("."),
        ),
    )
    .context("failed to resolve Java working directory")?;
    ensure!(
        working_dir.is_dir(),
        "Java working directory is not a directory"
    );
    Ok((snapshot, working_dir))
}

fn extract_previous_owned_runs(state: Option<&ClusterRunState>) -> HashMap<PathBuf, String> {
    let Some(state) = state else {
        return HashMap::new();
    };
    let mut owned = HashMap::new();
    for child in &state.children {
        if let ChildStopAction::Owned { spawned_run_id } = &child.action {
            owned.insert(child.path.clone(), spawned_run_id.clone());
        }
    }
    owned
}

fn resolve_parent_auth_api_url_from_state(
    state: Option<&ClusterRunState>,
    snapshot: &NodeConfigSnapshot,
) -> Option<String> {
    if let Some(state) = state {
        return state.auth_api_url.clone();
    }
    snapshot
        .config
        .authlib_injector
        .as_ref()
        .map(|auth| auth.api_url.clone())
}

/// Resolves the parent Velocity node's effective `authlib-injector.apiUrl` for child propagation:
/// uses the active run's persisted `cluster-state.json` when running (preserving CLI `-A`
/// overrides), and falls back to `node.toml` when stopped or when no cluster state exists yet.
fn resolve_active_parent_auth_api_url(
    parent_root: &Path,
    active_run_id: Option<&str>,
    snapshot: &NodeConfigSnapshot,
) -> Result<Option<String>> {
    let state = match active_run_id {
        Some(run_id) => cluster_state::read_for_workspace(parent_root, run_id)?,
        None => None,
    };
    Ok(resolve_parent_auth_api_url_from_state(
        state.as_ref(),
        snapshot,
    ))
}

async fn send_velocity_reload(root: &Path, run_id: &str) -> Result<bool> {
    let input = CommandInput {
        reference: ShimRef {
            server: root.to_path_buf(),
            run_id: run_id.to_owned(),
        },
        expected_domain: Some(HostDomain::Node),
        listener_id: uuid::Uuid::new_v4().to_string(),
        visibility: CommandVisibility::Internal,
        command_id: uuid::Uuid::new_v4().to_string(),
        payload: CommandPayload::literal("velocity reload"),
        require_rcon: false,
    };
    let (result, _) = shim::call::<CommandResult>(Request::Command(input)).await?;
    Ok(result.status == CommandStatus::Accepted)
}

/// Read-only cycle guard for an already-running child Velocity node: checks whether its declared
/// `[cluster.servers]` (directly or through nested Velocity nodes) point back into `ancestors`.
fn check_running_node_cycle(node_root: &Path, ancestors: &[PathBuf]) -> Result<()> {
    let mut stack = vec![node_root.to_path_buf()];
    let mut visited = HashSet::new();
    while let Some(current) = stack.pop() {
        if !visited.insert(current.clone()) {
            continue;
        }
        let Ok(lock) = WorkspaceLock::acquire_read(&current) else {
            continue;
        };
        let Ok(snapshot) =
            node_config::read_snapshot_locked(&current, &lock, &NodeOverrides::default())
        else {
            continue;
        };
        let Some(cluster) = snapshot.config.cluster else {
            continue;
        };
        for (route, entry) in &cluster.servers {
            let ClusterServerEntry::Managed(managed) = entry else {
                continue;
            };
            let raw = resolve_child_path(&current, &managed.path);
            let Ok(child_canonical) = std::fs::canonicalize(&raw) else {
                continue;
            };
            if ancestors.contains(&child_canonical) {
                bail!(
                    "cluster cycle detected: running child node {} route {:?} points back to ancestor {}",
                    current.display(),
                    route,
                    child_canonical.display()
                );
            }
            if matches!(workspace::kind(&child_canonical), Ok(Kind::Node)) {
                stack.push(child_canonical);
            }
        }
    }
    Ok(())
}

async fn preflight_velocity_toml_bind_port(
    working_dir: &Path,
    entry: &node_config::JavaEntry,
) -> Result<Option<NonZeroU16>> {
    let working_dir = working_dir.to_path_buf();
    let entry = entry.clone();
    tokio::task::spawn_blocking(move || {
        velocity_toml::inspect_initial_velocity_toml_bind_port(&working_dir, &entry)
    })
    .await
    .context("velocity.toml preflight task panicked")?
}

fn reserve_static_node_self_port(
    snapshot: &NodeConfigSnapshot,
    working_dir: &Path,
    initial_template_bind: Option<NonZeroU16>,
    ctx: &mut ClusterLaunchCtx,
) -> Result<()> {
    match port::resolve_node_self_port(&snapshot.config, working_dir)? {
        ConfiguredPort::Port(port) => {
            ctx.used_ports.insert(port.get());
        }
        ConfiguredPort::Missing => {
            if let Some(port) = initial_template_bind {
                ctx.used_ports.insert(port.get());
            }
        }
        ConfiguredPort::Unknown => {}
    }
    Ok(())
}

pub(crate) fn resolve_child_path(parent_root: &Path, configured: &str) -> PathBuf {
    let path = Path::new(configured);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        parent_root.join(path)
    }
}
