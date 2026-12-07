//! On-demand read-only DFS cluster topology status collector.
//!
//! Traverses `[cluster.servers]` recursively from a root Velocity Node without starting
//! processes, writing files, or maintaining persistent connections. Detects cycles,
//! folds shared DAG targets, compares shim `planned_port` against parent `velocity.toml`
//! routes for drift, and reports per-edge ownership and launch origin.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    future::Future,
    num::NonZeroU16,
    path::{Path, PathBuf},
    pin::Pin,
};

use anyhow::{Context, Result};
use kacco_lib::local::{
    managed::journal::WorkspaceLock,
    mc::server::{self as mc_server, ServerLoader},
    node::{
        self as node_lib, NodeIdentity,
        config::{
            self as node_config, ClusterConfig, ClusterPortPolicy, ClusterServerEntry, NodeConfig,
            NodeOverrides, OnStopPolicy,
        },
        velocity_toml::{self, format_host_port},
    },
};
use serde::{Deserialize, Serialize};

use super::{launch::resolve_child_path, port};
use crate::{
    operations::shim::{
        FullStatusInput, FullStatusOutput, LaunchOrigin, NodeStage, RuntimeState, ServerStage,
        State,
    },
    shim::{
        self,
        cluster_state::{self, ChildStopAction},
    },
    workspace::{self, HostDomain, Kind},
};

/// Target classification for an edge in [`ClusterStatusGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClusterTargetKind {
    Managed,
    External,
}

/// Diagnostic status flag for an edge in [`ClusterStatusGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphNodeFlag {
    Ok,
    Shared,
    Cycle,
    Drift,
    Offline,
    Error,
}

impl GraphNodeFlag {
    /// Stable lowercase TSV representation (`ok`, `shared`, `cycle`, `drift`, `offline`, `error`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Shared => "shared",
            Self::Cycle => "cycle",
            Self::Drift => "drift",
            Self::Offline => "offline",
            Self::Error => "error",
        }
    }
}

/// Recursive on-demand read-only topology snapshot rooted at a Velocity Node with `[cluster]`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterStatusGraph {
    /// Canonical path of the root Velocity Node.
    pub root_path: PathBuf,
    /// Lowercase loader key of the root Velocity Node (`"velocity"` or `"unrecognized"`).
    pub root_loader: String,
    /// Current `[servers]` route-to-address mappings read from the root's `velocity.toml`.
    #[serde(default)]
    pub root_routes: BTreeMap<String, String>,
    /// Direct cluster children of the root node in route order, with nested subtrees.
    #[serde(default)]
    pub children: Vec<ClusterGraphNode>,
    /// Canonical paths of managed workspaces referenced more than once across the DAG.
    #[serde(default)]
    pub shared_targets: BTreeSet<PathBuf>,
}

/// One traversed edge (and optional nested subtree) in [`ClusterStatusGraph`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClusterGraphNode {
    /// Canonical path of the parent Velocity Node declaring this route.
    pub parent_path: PathBuf,
    /// Velocity `[servers]` route key declared under `[cluster.servers]`.
    pub route: String,
    /// Managed local workspace vs unmanaged external endpoint.
    pub target_kind: ClusterTargetKind,
    /// Canonical workspace path (or raw configured path on resolution error) for managed targets,
    /// or `host:port` for external targets.
    pub target: String,
    /// Resolved local workspace domain (`Server` or `Node`) when inspectable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub domain: Option<HostDomain>,
    /// Lowercase loader key (`"paper"`, `"fabric"`, `"forge"`, `"neoforge"`, `"purpur"`,
    /// `"folia"`, `"leaves"`, `"vanilla"`, `"velocity"`, `"unrecognized"`, or `"external"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    /// Runtime lifecycle state for managed targets (`None` for external, `NoManagedRun`, or error).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<State>,
    /// Compact stage label derived from `state` (`"starting"`, `"done"`, `"stopping"`, `"exited"`, etc.).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uptime_ms: Option<u64>,
    /// Deterministic `planned_port` reported by a running managed child's shim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_port: Option<NonZeroU16>,
    /// Effective `host:port` planned for this edge (from parent's effective `host` and `planned_port`,
    /// or external `address`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planned_addr: Option<String>,
    /// Address currently recorded for `route` in the parent's `velocity.toml`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub routed_addr: Option<String>,
    /// Whether the running child's Java process is observed listening on its planned port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listening: Option<bool>,
    /// Declared port policy for managed children (`None` for external).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port_policy: Option<ClusterPortPolicy>,
    /// Effective `onStop` policy for managed children (`None` for external).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_stop: Option<OnStopPolicy>,
    /// `true` when the parent's active run spawned this child's current active run.
    #[serde(default)]
    pub spawned_by_parent: bool,
    /// Launch origin reported by the managed child's shim.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<LaunchOrigin>,
    /// Diagnostic status flag for this edge.
    pub flag: GraphNodeFlag,
    /// Human-readable drift detail when routed and planned addresses diverge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drift_detail: Option<String>,
    /// Error description when `flag == GraphNodeFlag::Error`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Nested children when this edge is an expanded Velocity Node with `[cluster]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<ClusterGraphNode>,
}

/// Collects a full on-demand read-only [`ClusterStatusGraph`] starting from `root_path`.
pub(crate) async fn collect_cluster_graph(
    root_path: &Path,
    root_config: &NodeConfig,
    root_cluster: &ClusterConfig,
    root_status: &FullStatusOutput,
) -> Result<ClusterStatusGraph> {
    let root_active_run_id = active_run_id(root_status);
    let root_path_owned = root_path.to_path_buf();
    let root_working_dir = resolve_working_dir(root_path, root_config);
    let root_run_id_owned = root_active_run_id.clone();
    let (root_loader, root_routes_opt, root_owned) = tokio::task::spawn_blocking(move || {
        let loader = read_node_loader(&root_path_owned);
        let routes = velocity_toml::read_servers(&root_working_dir).ok().flatten();
        let owned = load_owned_children(&root_path_owned, root_run_id_owned.as_deref());
        (loader, routes, owned)
    })
    .await
    .context("cluster root inspection task panicked")?;
    let root_has_velocity_toml = root_routes_opt.is_some();
    let root_routes = root_routes_opt.unwrap_or_default();

    let mut state = DfsState::new(root_path.to_path_buf());
    state.cache.insert(
        root_path.to_path_buf(),
        InspectedTarget::from_status(HostDomain::Node, root_loader.clone(), root_status),
    );

    let children = traverse_children(
        root_path,
        root_cluster,
        &root_routes,
        root_has_velocity_toml,
        root_active_run_id.as_deref(),
        &root_owned,
        &mut state,
    )
    .await;

    Ok(ClusterStatusGraph {
        root_path: root_path.to_path_buf(),
        root_loader,
        root_routes,
        children,
        shared_targets: state.shared_targets,
    })
}

struct DfsState {
    ancestors: Vec<PathBuf>,
    expanded: HashSet<PathBuf>,
    shared_targets: BTreeSet<PathBuf>,
    cache: HashMap<PathBuf, InspectedTarget>,
}

impl DfsState {
    fn new(root: PathBuf) -> Self {
        Self {
            ancestors: vec![root],
            expanded: HashSet::new(),
            shared_targets: BTreeSet::new(),
            cache: HashMap::new(),
        }
    }
}

#[derive(Clone)]
struct InspectedTarget {
    domain: HostDomain,
    loader: String,
    state: Option<State>,
    stage: Option<String>,
    run_id: Option<String>,
    pid: Option<u32>,
    uptime_ms: Option<u64>,
    planned_port: Option<NonZeroU16>,
    listening: Option<bool>,
    origin: Option<LaunchOrigin>,
    active_run_id: Option<String>,
}

impl InspectedTarget {
    fn from_status(domain: HostDomain, loader: String, status: &FullStatusOutput) -> Self {
        match status {
            FullStatusOutput::NoManagedRun { .. } => Self {
                domain,
                loader,
                state: None,
                stage: None,
                run_id: None,
                pid: None,
                uptime_ms: None,
                planned_port: None,
                listening: None,
                origin: None,
                active_run_id: None,
            },
            FullStatusOutput::Managed(full) => {
                let state = full.snapshot.state.clone();
                let stage = state_stage_label(&state);
                let run_id = Some(full.snapshot.reference.run_id.clone());
                let process = full.live.as_ref().and_then(|live| live.process.as_ref());
                let pid = process.map(|proc| proc.pid);
                let uptime_ms = process.map(|proc| proc.uptime_ms);
                let planned_port = port::extract_planned_port(full);
                let listening = port::extract_listening(full);
                let origin = Some(full.snapshot.origin.clone());
                let active = full
                    .live
                    .is_some()
                    .then(|| full.snapshot.reference.run_id.clone())
                    .filter(|_| !state.is_exited());
                Self {
                    domain,
                    loader,
                    state: Some(state),
                    stage,
                    run_id,
                    pid,
                    uptime_ms,
                    planned_port,
                    listening,
                    origin,
                    active_run_id: active,
                }
            }
        }
    }
}

fn traverse_children<'a>(
    parent_path: &'a Path,
    cluster: &'a ClusterConfig,
    parent_routes: &'a BTreeMap<String, String>,
    parent_has_velocity_toml: bool,
    parent_active_run_id: Option<&'a str>,
    parent_owned: &'a HashMap<PathBuf, String>,
    state: &'a mut DfsState,
) -> Pin<Box<dyn Future<Output = Vec<ClusterGraphNode>> + Send + 'a>> {
    Box::pin(async move {
        let mut nodes = Vec::with_capacity(cluster.servers.len());

        for (route, entry) in &cluster.servers {
            let routed_addr = lookup_route(parent_routes, route);
            match entry {
                ClusterServerEntry::External(external) => {
                    let (flag, drift_detail) = match routed_addr.as_deref() {
                        Some(routed) if routed == external.address => (GraphNodeFlag::Ok, None),
                        Some(routed) => (GraphNodeFlag::Drift, Some(format!("route={routed}"))),
                        None if parent_has_velocity_toml => {
                            (GraphNodeFlag::Drift, Some("not in velocity.toml".into()))
                        }
                        None => (GraphNodeFlag::Ok, None),
                    };
                    nodes.push(ClusterGraphNode {
                        parent_path: parent_path.to_path_buf(),
                        route: route.clone(),
                        target_kind: ClusterTargetKind::External,
                        target: external.address.clone(),
                        domain: None,
                        loader: Some("external".to_owned()),
                        state: None,
                        stage: None,
                        run_id: None,
                        pid: None,
                        uptime_ms: None,
                        planned_port: None,
                        planned_addr: Some(external.address.clone()),
                        routed_addr,
                        listening: None,
                        port_policy: None,
                        on_stop: None,
                        spawned_by_parent: false,
                        origin: None,
                        flag,
                        drift_detail,
                        error: None,
                        children: Vec::new(),
                    });
                }
                ClusterServerEntry::Managed(managed) => {
                    let effective_on_stop = cluster.effective_on_stop(managed);
                    let effective_host = cluster.effective_host(managed);
                    let raw_path = resolve_child_path(parent_path, &managed.path);
                    let canonical = match std::fs::canonicalize(&raw_path) {
                        Ok(path) => path,
                        Err(error) => {
                            nodes.push(error_node(
                                parent_path,
                                route,
                                raw_path.display().to_string(),
                                None,
                                routed_addr,
                                managed.port,
                                effective_on_stop,
                                format!("failed to resolve workspace path: {error}"),
                            ));
                            continue;
                        }
                    };

                    let is_cycle = state.ancestors.contains(&canonical);
                    let is_shared = !is_cycle && state.expanded.contains(&canonical);
                    if is_shared {
                        state.shared_targets.insert(canonical.clone());
                    }

                    let inspected = match inspect_managed_target(&canonical, state).await {
                        Ok(target) => target,
                        Err((domain, error)) => {
                            nodes.push(error_node(
                                parent_path,
                                route,
                                canonical.display().to_string(),
                                domain,
                                routed_addr,
                                managed.port,
                                effective_on_stop,
                                format!("{error:#}"),
                            ));
                            continue;
                        }
                    };

                    let planned_addr = inspected
                        .planned_port
                        .map(|port| format_host_port(effective_host, port));
                    let spawned_by_parent = compute_spawned_by_parent(
                        parent_path,
                        parent_active_run_id,
                        parent_owned,
                        &canonical,
                        &inspected,
                    );

                    let (flag, drift_detail) = if is_cycle {
                        (GraphNodeFlag::Cycle, None)
                    } else {
                        let (base_flag, drift) = compute_managed_flag(
                            inspected.state.as_ref(),
                            planned_addr.as_deref(),
                            routed_addr.as_deref(),
                            parent_has_velocity_toml,
                        );
                        if is_shared {
                            (GraphNodeFlag::Shared, drift)
                        } else {
                            (base_flag, drift)
                        }
                    };

                    let mut children = Vec::new();
                    if !is_cycle && !is_shared {
                        state.expanded.insert(canonical.clone());
                        if inspected.domain == HostDomain::Node {
                            let child_root = canonical.clone();
                            let child_run_id = inspected.active_run_id.clone();
                            let nested = tokio::task::spawn_blocking(move || {
                                let (child_config, child_cluster) =
                                    read_node_cluster_config(&child_root)?;
                                let child_working_dir =
                                    resolve_working_dir(&child_root, &child_config);
                                let child_routes_opt =
                                    velocity_toml::read_servers(&child_working_dir).ok().flatten();
                                let child_owned =
                                    load_owned_children(&child_root, child_run_id.as_deref());
                                Some((child_cluster, child_routes_opt, child_owned))
                            })
                            .await
                            .ok()
                            .flatten();
                            if let Some((child_cluster, child_routes_opt, child_owned)) = nested {
                                let child_has_velocity_toml = child_routes_opt.is_some();
                                let child_routes = child_routes_opt.unwrap_or_default();
                                state.ancestors.push(canonical.clone());
                                children = traverse_children(
                                    &canonical,
                                    &child_cluster,
                                    &child_routes,
                                    child_has_velocity_toml,
                                    inspected.active_run_id.as_deref(),
                                    &child_owned,
                                    state,
                                )
                                .await;
                                state.ancestors.pop();
                            }
                        }
                    }

                    nodes.push(ClusterGraphNode {
                        parent_path: parent_path.to_path_buf(),
                        route: route.clone(),
                        target_kind: ClusterTargetKind::Managed,
                        target: canonical.display().to_string(),
                        domain: Some(inspected.domain),
                        loader: Some(inspected.loader),
                        state: inspected.state,
                        stage: inspected.stage,
                        run_id: inspected.run_id,
                        pid: inspected.pid,
                        uptime_ms: inspected.uptime_ms,
                        planned_port: inspected.planned_port,
                        planned_addr,
                        routed_addr,
                        listening: inspected.listening,
                        port_policy: Some(managed.port),
                        on_stop: Some(effective_on_stop),
                        spawned_by_parent,
                        origin: inspected.origin,
                        flag,
                        drift_detail,
                        error: None,
                        children,
                    });
                }
            }
        }

        nodes
    })
}

async fn inspect_managed_target(
    canonical: &Path,
    state: &mut DfsState,
) -> std::result::Result<InspectedTarget, (Option<HostDomain>, anyhow::Error)> {
    if let Some(cached) = state.cache.get(canonical) {
        return Ok(cached.clone());
    }

    let canonical_owned = canonical.to_path_buf();
    let (domain, loader) = tokio::task::spawn_blocking(move || {
        let kind = workspace::kind(&canonical_owned).map_err(|error| (None, error))?;
        let domain = match kind {
            Kind::Server => HostDomain::Server,
            Kind::Node => HostDomain::Node,
            Kind::Remote => {
                return Err((
                    None,
                    workspace::WorkspaceError::RemoteTargetNotLocal {
                        path: canonical_owned,
                        expected: None,
                    }
                    .into(),
                ));
            }
        };
        workspace::require_current_for_domain(&canonical_owned, domain)
            .map_err(|error| (Some(domain), error))?;
        let loader = match domain {
            HostDomain::Server => read_server_loader(&canonical_owned),
            HostDomain::Node => read_node_loader(&canonical_owned),
        };
        Ok((domain, loader))
    })
    .await
    .map_err(|error| (None, anyhow::anyhow!("target inspection task panicked: {error}")))??;
    let status = shim::full_status(FullStatusInput {
        server: canonical.to_path_buf(),
        expected_domain: Some(domain),
    })
    .await
    .map_err(|error| (Some(domain), error))?;

    let target = InspectedTarget::from_status(domain, loader, &status);
    state.cache.insert(canonical.to_path_buf(), target.clone());
    Ok(target)
}

fn compute_managed_flag(
    state: Option<&State>,
    planned_addr: Option<&str>,
    routed_addr: Option<&str>,
    parent_has_velocity_toml: bool,
) -> (GraphNodeFlag, Option<String>) {
    let Some(State::Running { .. }) = state else {
        return (GraphNodeFlag::Offline, None);
    };
    match (planned_addr, routed_addr) {
        (Some(planned), Some(routed)) if planned == routed => (GraphNodeFlag::Ok, None),
        (Some(_), Some(routed)) => (GraphNodeFlag::Drift, Some(format!("route={routed}"))),
        (Some(_), None) if parent_has_velocity_toml => {
            (GraphNodeFlag::Drift, Some("not in velocity.toml".into()))
        }
        (Some(_), None) => (GraphNodeFlag::Drift, Some("velocity.toml missing".into())),
        (None, _) => (GraphNodeFlag::Drift, Some("unknown planned port".into())),
    }
}

fn compute_spawned_by_parent(
    parent_path: &Path,
    parent_active_run_id: Option<&str>,
    parent_owned: &HashMap<PathBuf, String>,
    child_canonical: &Path,
    child: &InspectedTarget,
) -> bool {
    let Some(child_run_id) = child.active_run_id.as_deref() else {
        return false;
    };
    if parent_owned
        .get(child_canonical)
        .is_some_and(|recorded| recorded == child_run_id)
    {
        return true;
    }
    parent_active_run_id.is_some_and(|parent_run_id| {
        matches!(
            child.origin.as_ref(),
            Some(LaunchOrigin::Cluster {
                parent,
                parent_run_id: origin_parent_run_id,
                ..
            }) if parent == parent_path && origin_parent_run_id.as_deref() == Some(parent_run_id)
        )
    })
}

fn lookup_route(routes: &BTreeMap<String, String>, route: &str) -> Option<String> {
    routes.get(route).cloned().or_else(|| {
        routes
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(route))
            .map(|(_, value)| value.clone())
    })
}

fn read_node_cluster_config(root: &Path) -> Option<(NodeConfig, ClusterConfig)> {
    let lock = WorkspaceLock::acquire_read(root).ok()?;
    let snapshot = node_config::read_snapshot_locked(root, &lock, &NodeOverrides::default()).ok()?;
    let cluster = snapshot.config.cluster.clone()?;
    Some((snapshot.config, cluster))
}

fn resolve_working_dir(root: &Path, config: &NodeConfig) -> PathBuf {
    root.join(config.process.working_directory.as_deref().unwrap_or("."))
}

fn read_node_loader(root: &Path) -> String {
    match node_lib::inspect_metadata(root) {
        Ok(snapshot) => match snapshot.metadata.node {
            NodeIdentity::Velocity { .. } => "velocity".to_owned(),
            NodeIdentity::Unrecognized => "unrecognized".to_owned(),
        },
        Err(_) => "velocity".to_owned(),
    }
}

fn read_server_loader(root: &Path) -> String {
    match mc_server::inspect_metadata(root) {
        Ok(snapshot) => match snapshot.metadata.loader {
            ServerLoader::Vanilla => "vanilla".to_owned(),
            ServerLoader::Unrecognized => "unrecognized".to_owned(),
            ServerLoader::Known { kind, .. } => kind.as_str().to_owned(),
        },
        Err(_) => "unrecognized".to_owned(),
    }
}

fn active_run_id(status: &FullStatusOutput) -> Option<String> {
    let FullStatusOutput::Managed(full) = status else {
        return None;
    };
    full.live
        .is_some()
        .then(|| full.snapshot.reference.run_id.clone())
        .filter(|_| !full.snapshot.state.is_exited())
}

fn load_owned_children(root: &Path, active_run_id: Option<&str>) -> HashMap<PathBuf, String> {
    let Some(run_id) = active_run_id else {
        return HashMap::new();
    };
    let Ok(Some(state)) = cluster_state::read_for_workspace(root, run_id) else {
        return HashMap::new();
    };
    let mut owned = HashMap::new();
    for child in state.children {
        if let ChildStopAction::Owned { spawned_run_id } = child.action {
            owned.insert(child.path, spawned_run_id);
        }
    }
    owned
}

fn state_stage_label(state: &State) -> Option<String> {
    match state.runtime()? {
        RuntimeState::Server { stage, .. } => Some(match stage {
            ServerStage::StartingOrUnknown => "starting".to_owned(),
            ServerStage::GeneratingChunks(progress) => format!("generating_chunks:{progress}%"),
            ServerStage::Done => "done".to_owned(),
            ServerStage::Stopping => "stopping".to_owned(),
            ServerStage::Exited => "exited".to_owned(),
        }),
        RuntimeState::Node { stage } => Some(match stage {
            NodeStage::Starting => "starting".to_owned(),
            NodeStage::Done => "done".to_owned(),
            NodeStage::Stopping => "stopping".to_owned(),
            NodeStage::Exited => "exited".to_owned(),
        }),
    }
}

#[allow(clippy::too_many_arguments)]
fn error_node(
    parent_path: &Path,
    route: &str,
    target: String,
    domain: Option<HostDomain>,
    routed_addr: Option<String>,
    port_policy: ClusterPortPolicy,
    on_stop: OnStopPolicy,
    error: String,
) -> ClusterGraphNode {
    ClusterGraphNode {
        parent_path: parent_path.to_path_buf(),
        route: route.to_owned(),
        target_kind: ClusterTargetKind::Managed,
        target,
        domain,
        loader: None,
        state: None,
        stage: None,
        run_id: None,
        pid: None,
        uptime_ms: None,
        planned_port: None,
        planned_addr: None,
        routed_addr,
        listening: None,
        port_policy: Some(port_policy),
        on_stop: Some(on_stop),
        spawned_by_parent: false,
        origin: None,
        flag: GraphNodeFlag::Error,
        drift_detail: None,
        error: Some(error),
        children: Vec::new(),
    }
}
