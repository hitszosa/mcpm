//! Unified output contract for static `status` (`Console`, `TSV`, `JSON`) and dynamic
//! `status -d` (`TUI`, `Console`, `TSV`, `JSON`) across Minecraft Server, Velocity Node, and
//! Velocity Cluster topology views.

use std::{
    borrow::Cow,
    io::{self, Write},
    net::SocketAddr,
};

use clap::ValueEnum;
use kacco::{
    operations::{
        shim::{
            ExitReason, FullStatusOutput, LaunchOrigin, LiveEndpoints, LiveProcessStatus,
            LiveRuntimeStatus, NetworkStatus, NodeObservedEndpoints, RuntimeChannel, RuntimeState,
            ServerObservedEndpoints, ServerStage, State,
        },
        status::{
            ClusterGraphNode, ClusterStatusGraph, ClusterStatusOutput, ClusterTargetKind,
            GraphNodeFlag, StatusQueryOutput,
        },
    },
    workspace::HostDomain,
};
use kacco_lib::local::mc::server::properties::RconEndpointConfig;

use super::{graph, runtime, status_views};
use crate::{
    output::{
        ConsoleMode, ModeSpec, StableLabel, ToConsole, ToJson, ToTsv, TsvColumn,
        tsv::{write_columns_header, write_columns_row},
    },
    server::RemoteInfo,
};

/// Supported output modes for static `mcpm [node] status` (`Console` on TTY, `TSV` on non-TTY).
pub(crate) const MODE: ModeSpec = ModeSpec::table();

/// Supported output modes for dynamic `mcpm [node] status -d` (`TUI` on TTY, `TSV` on non-TTY).
pub(crate) const DYNAMIC_MODE: ModeSpec = ModeSpec::tui_table();

/// Unified 27-column TSV schema shared across Server, single Node, and Cluster topology views.
///
/// Cross-view column selection never errors: columns inapplicable to the active view render as `""`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub(crate) enum StatusColumn {
    ParentPath,
    Route,
    TargetKind,
    Target,
    Domain,
    Loader,
    State,
    Stage,
    RunId,
    Pid,
    UptimeMs,
    PlannedPort,
    PortSource,
    PlannedAddr,
    RoutedAddr,
    Listen,
    Listening,
    JavaListen,
    RconEndpoint,
    RconListen,
    RconStatus,
    Listeners,
    PortPolicy,
    OnStop,
    Origin,
    Flag,
    Detail,
}

impl StatusColumn {
    /// Default 15 TSV columns for single Minecraft Server status.
    pub(crate) const SERVER_DEFAULTS: &'static [Self] = &[
        Self::Target,
        Self::State,
        Self::Stage,
        Self::RunId,
        Self::Pid,
        Self::UptimeMs,
        Self::PlannedPort,
        Self::PortSource,
        Self::Listen,
        Self::RconEndpoint,
        Self::RconListen,
        Self::RconStatus,
        Self::Listeners,
        Self::Origin,
        Self::Detail,
    ];

    /// Default 13 TSV columns for single Velocity Node status.
    pub(crate) const NODE_DEFAULTS: &'static [Self] = &[
        Self::Target,
        Self::State,
        Self::Stage,
        Self::RunId,
        Self::Pid,
        Self::UptimeMs,
        Self::PlannedPort,
        Self::PortSource,
        Self::Listen,
        Self::JavaListen,
        Self::Listeners,
        Self::Origin,
        Self::Detail,
    ];

    /// Default 17 TSV columns for Velocity cluster topology status.
    pub(crate) const CLUSTER_DEFAULTS: &'static [Self] = &[
        Self::ParentPath,
        Self::Route,
        Self::TargetKind,
        Self::Target,
        Self::Domain,
        Self::Loader,
        Self::State,
        Self::Stage,
        Self::RunId,
        Self::Pid,
        Self::PlannedAddr,
        Self::RoutedAddr,
        Self::Listening,
        Self::PortPolicy,
        Self::OnStop,
        Self::Origin,
        Self::Flag,
    ];

    /// Selects the default column subset matching the resolved status view.
    pub(crate) fn defaults_for(status: &StatusQueryOutput) -> &'static [Self] {
        match status {
            StatusQueryOutput::Single(single) => match single.domain() {
                HostDomain::Server => Self::SERVER_DEFAULTS,
                HostDomain::Node => Self::NODE_DEFAULTS,
            },
            StatusQueryOutput::Cluster(_) => Self::CLUSTER_DEFAULTS,
        }
    }
}

impl TsvColumn for StatusColumn {
    const ALL: &'static [Self] = &[
        Self::ParentPath,
        Self::Route,
        Self::TargetKind,
        Self::Target,
        Self::Domain,
        Self::Loader,
        Self::State,
        Self::Stage,
        Self::RunId,
        Self::Pid,
        Self::UptimeMs,
        Self::PlannedPort,
        Self::PortSource,
        Self::PlannedAddr,
        Self::RoutedAddr,
        Self::Listen,
        Self::Listening,
        Self::JavaListen,
        Self::RconEndpoint,
        Self::RconListen,
        Self::RconStatus,
        Self::Listeners,
        Self::PortPolicy,
        Self::OnStop,
        Self::Origin,
        Self::Flag,
        Self::Detail,
    ];

    fn name(self) -> &'static str {
        match self {
            Self::ParentPath => "parent_path",
            Self::Route => "route",
            Self::TargetKind => "target_kind",
            Self::Target => "target",
            Self::Domain => "domain",
            Self::Loader => "loader",
            Self::State => "state",
            Self::Stage => "stage",
            Self::RunId => "run_id",
            Self::Pid => "pid",
            Self::UptimeMs => "uptime_ms",
            Self::PlannedPort => "planned_port",
            Self::PortSource => "port_source",
            Self::PlannedAddr => "planned_addr",
            Self::RoutedAddr => "routed_addr",
            Self::Listen => "listen",
            Self::Listening => "listening",
            Self::JavaListen => "java_listen",
            Self::RconEndpoint => "rcon_endpoint",
            Self::RconListen => "rcon_listen",
            Self::RconStatus => "rcon_status",
            Self::Listeners => "listeners",
            Self::PortPolicy => "port_policy",
            Self::OnStop => "on_stop",
            Self::Origin => "origin",
            Self::Flag => "flag",
            Self::Detail => "detail",
        }
    }
}

/// Unified non-interactive output model for `status` and dynamic `status -d` frames
/// (`Console`, `TSV`, and `JSON`).
pub(crate) struct Output<'a> {
    pub(crate) status: &'a StatusQueryOutput,
    pub(crate) remote: Option<&'a RemoteInfo>,
}

/// Stable JSON wire specifications for static `status --json` and dynamic `status -d --json`.
pub(crate) mod json {
    use std::collections::BTreeMap;

    use crate::output::{
        json::JsonOutput,
        shared::{managed::runtime, workspace},
    };

    kacco_json::json! {
        #![derive(Debug)]
        #![json(serialize_only)]

        /// Top-level JSON payload for `mcpm [node] status --json` (and each NDJSON frame of `status -d`).
        #[serde(tag = "mode", rename_all = "snake_case")]
        pub(crate) enum Status {
            Single(SingleStatus),
            Cluster {
                root: SingleStatus,
                graph: {
                    root_path: String,
                    root_loader: String,
                    root_routes: BTreeMap<String, String>,
                    shared_targets: [String],
                    children: [ClusterNode],
                },
            },
        }

        /// Single-instance Server or Velocity Node status payload (reused verbatim as `Status::Cluster::root`).
        pub(crate) struct SingleStatus {
            domain: String,
            server: String,
            managed: bool,
            run_id: Option<String>,
            state: String,
            stage: Option<String>,
            chunk_progress: Option<u8>,
            origin: Option<runtime::json::Origin>,
            channel: Option<{
                communication: String,
                actual: String,
            }>,
            logs: Option<runtime::json::CursorRange>,
            restarting: Option<runtime::json::Restarting>,
            exit: Option<runtime::json::ExitReason>,
            live: Option<{
                listeners: usize,
                process: Option<{
                    pid: u32,
                    uptime_ms: u64,
                    planned_port: Option<{
                        port: u16,
                        source: String,
                    }>,
                    network_available: bool,
                    listen: [String],
                    java_listen: [String],
                    rcon: Option<{
                        config: String,
                        host: Option<String>,
                        port: Option<u16>,
                        default_port: Option<bool>,
                        listen: Option<[String]>,
                        status: Option<String>,
                    }>,
                }>,
            }>,
            remote: Option<workspace::json::Remote>,
        }

        pub(crate) struct ClusterNode {
            parent_path: String,
            route: String,
            target_kind: String,
            target: String,
            domain: Option<String>,
            loader: Option<String>,
            state: String,
            stage: Option<String>,
            run_id: Option<String>,
            pid: Option<u32>,
            uptime_ms: Option<u64>,
            planned_port: Option<u16>,
            planned_addr: Option<String>,
            routed_addr: Option<String>,
            listening: Option<bool>,
            port_policy: Option<String>,
            on_stop: Option<String>,
            spawned_by_parent: bool,
            origin: Option<runtime::json::Origin>,
            restarting: Option<runtime::json::Restarting>,
            exit: Option<runtime::json::ExitReason>,
            flag: String,
            drift_detail: Option<String>,
            error: Option<String>,
            children: [ClusterNode],
        }
    }

    impl JsonOutput for Status {}
}

impl ToJson for Output<'_> {
    type Spec = json::Status;

    fn to_json(&self) -> Self::Spec {
        match self.status {
            StatusQueryOutput::Single(single) => {
                json::Status::Single(single_to_json(single, self.remote))
            }
            StatusQueryOutput::Cluster(cluster) => json::Status::Cluster {
                root: single_to_json(&cluster.root, self.remote),
                graph: graph_to_json(&cluster.graph),
            },
        }
    }
}

impl ToConsole for Output<'_> {
    fn to_console(&self, out: &mut impl Write, mode: ConsoleMode) -> io::Result<()> {
        match self.status {
            StatusQueryOutput::Single(single) => match single.domain() {
                HostDomain::Server => {
                    status_views::server::write_console(out, single, self.remote, mode)
                }
                HostDomain::Node => {
                    status_views::node::write_console(out, single, self.remote, mode)
                }
            },
            StatusQueryOutput::Cluster(cluster) => {
                graph::write_console(out, cluster, self.remote, mode)
            }
        }
    }
}

impl ToTsv for Output<'_> {
    type Column = StatusColumn;

    fn to_tsv(
        &self,
        out: &mut impl Write,
        columns: &[Self::Column],
        headers: bool,
    ) -> io::Result<()> {
        write_columns_header(out, headers, columns)?;
        match self.status {
            StatusQueryOutput::Single(single) => write_single_tsv_row(out, single, None, columns),
            StatusQueryOutput::Cluster(cluster) => {
                write_single_tsv_row(out, &cluster.root, Some(cluster), columns)?;
                write_cluster_children_tsv(out, &cluster.graph.children, columns)
            }
        }
    }
}

/// Formats `host:port`, bracketing raw IPv6 literals.
///
/// Single source of truth reused by both TSV/JSON projection and Console renderers.
pub(crate) fn format_endpoint(host: &str, port: u16) -> String {
    if host.contains(':') && !host.starts_with('[') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    }
}

/// Formats a [`LaunchOrigin`] into its canonical single-line wire string
/// (`direct` or `cluster:<route>@<parent>[#<parent_run_id>]`).
pub(crate) fn format_origin(origin: &LaunchOrigin) -> Cow<'static, str> {
    match origin {
        LaunchOrigin::Direct => Cow::Borrowed("direct"),
        LaunchOrigin::Cluster {
            parent,
            parent_run_id: Some(parent_run_id),
            route,
        } => Cow::Owned(format!(
            "cluster:{route}@{}#{parent_run_id}",
            parent.to_string_lossy()
        )),
        LaunchOrigin::Cluster {
            parent,
            parent_run_id: None,
            route,
        } => Cow::Owned(format!("cluster:{route}@{}", parent.to_string_lossy())),
    }
}

fn single_to_json(status: &FullStatusOutput, remote: Option<&RemoteInfo>) -> json::SingleStatus {
    let remote_json = remote.map(ToJson::to_json);
    let FullStatusOutput::Managed(full) = status else {
        let (server, domain) = match status {
            FullStatusOutput::NoManagedRun { server, domain } => (
                server.to_string_lossy().into_owned(),
                domain.stable_label().to_owned(),
            ),
            FullStatusOutput::Managed(_) => unreachable!(),
        };
        return json::SingleStatus {
            domain,
            server,
            managed: false,
            run_id: None,
            state: "no_managed_run".to_owned(),
            stage: None,
            chunk_progress: None,
            origin: None,
            channel: None,
            logs: None,
            restarting: None,
            exit: None,
            live: None,
            remote: remote_json,
        };
    };

    let snapshot = &full.snapshot;
    let runtime_state = snapshot.state.runtime();
    let chunk_progress = match runtime_state {
        Some(RuntimeState::Server {
            stage: ServerStage::GeneratingChunks(progress),
            ..
        }) => Some(progress),
        _ => None,
    };
    let channel = match snapshot.channel {
        RuntimeChannel::Server {
            communication,
            actual,
        } => json::single_status::Channel {
            communication: communication.stable_label().to_owned(),
            actual: actual.stable_label().to_owned(),
        },
        RuntimeChannel::Node => json::single_status::Channel {
            communication: "stdin".to_owned(),
            actual: "stdin".to_owned(),
        },
    };

    json::SingleStatus {
        domain: snapshot.domain().stable_label().to_owned(),
        server: snapshot.reference.server.to_string_lossy().into_owned(),
        managed: true,
        run_id: Some(snapshot.reference.run_id.clone()),
        state: snapshot.state.stable_label().to_owned(),
        stage: runtime_state.map(|rt| rt.stable_label().to_owned()),
        chunk_progress,
        origin: Some(snapshot.origin.to_json()),
        channel: Some(channel),
        logs: Some(snapshot.logs.to_json()),
        restarting: runtime::json::Restarting::try_from(&snapshot.state).ok(),
        exit: snapshot.state.exit_reason().map(ToJson::to_json),
        live: full
            .live
            .as_ref()
            .map(|live| live_to_json(live, &snapshot.state)),
        remote: remote_json,
    }
}

fn live_to_json(live: &LiveRuntimeStatus, state: &State) -> json::single_status::Live {
    json::single_status::Live {
        listeners: live.listeners,
        process: live
            .process
            .as_ref()
            .map(|process| process_to_json(process, state)),
    }
}

fn process_to_json(
    process: &LiveProcessStatus,
    state: &State,
) -> json::single_status::live::Process {
    use json::single_status::live::{
        Process,
        process::{PlannedPort, Rcon},
    };

    match &process.endpoints {
        LiveEndpoints::Server {
            game_port,
            rcon_config,
            network,
        } => {
            let (network_available, listen, java_listen, rcon_listen) = match network {
                NetworkStatus::Observed {
                    endpoints:
                        ServerObservedEndpoints {
                            game_listen,
                            rcon_listen,
                        },
                    java_listen,
                } => (
                    true,
                    game_listen.iter().map(ToString::to_string).collect(),
                    java_listen.iter().map(ToString::to_string).collect(),
                    rcon_listen
                        .as_ref()
                        .map(|addrs| addrs.iter().map(ToString::to_string).collect()),
                ),
                NetworkStatus::Unavailable => (false, Vec::new(), Vec::new(), None),
            };
            let rcon_status = state
                .rcon_status()
                .map(|status| status.stable_label().to_owned());
            let rcon = match rcon_config {
                RconEndpointConfig::Configured {
                    host,
                    port,
                    default_port,
                } => Rcon {
                    config: rcon_config.stable_label().to_owned(),
                    host: Some(host.clone()),
                    port: Some(*port),
                    default_port: Some(*default_port),
                    listen: rcon_listen,
                    status: rcon_status,
                },
                RconEndpointConfig::Disabled | RconEndpointConfig::Invalid => Rcon {
                    config: rcon_config.stable_label().to_owned(),
                    host: None,
                    port: None,
                    default_port: None,
                    listen: rcon_listen,
                    status: rcon_status,
                },
            };
            Process {
                pid: process.pid,
                uptime_ms: process.uptime_ms,
                planned_port: game_port.map(|planned| PlannedPort {
                    port: planned.port.get(),
                    source: planned.source.stable_label().to_owned(),
                }),
                network_available,
                listen,
                java_listen,
                rcon: Some(rcon),
            }
        }
        LiveEndpoints::Node {
            proxy_port,
            network,
        } => {
            let (network_available, listen, java_listen) = match network {
                NetworkStatus::Observed {
                    endpoints: NodeObservedEndpoints { proxy_listen },
                    java_listen,
                } => (
                    true,
                    proxy_listen.iter().map(ToString::to_string).collect(),
                    java_listen.iter().map(ToString::to_string).collect(),
                ),
                NetworkStatus::Unavailable => (false, Vec::new(), Vec::new()),
            };
            Process {
                pid: process.pid,
                uptime_ms: process.uptime_ms,
                planned_port: proxy_port.map(|planned| PlannedPort {
                    port: planned.port.get(),
                    source: planned.source.stable_label().to_owned(),
                }),
                network_available,
                listen,
                java_listen,
                rcon: None,
            }
        }
    }
}

fn graph_to_json(graph: &ClusterStatusGraph) -> json::status::Graph {
    json::status::Graph {
        root_path: graph.root_path.to_string_lossy().into_owned(),
        root_loader: graph.root_loader.clone(),
        root_routes: graph.root_routes.clone(),
        shared_targets: graph
            .shared_targets
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect(),
        children: graph.children.iter().map(node_to_json).collect(),
    }
}

fn node_to_json(node: &ClusterGraphNode) -> json::ClusterNode {
    json::ClusterNode {
        parent_path: node.parent_path.to_string_lossy().into_owned(),
        route: node.route.clone(),
        target_kind: node.target_kind.stable_label().to_owned(),
        target: node.target.clone(),
        domain: node.domain.map(|domain| domain.stable_label().to_owned()),
        loader: node.loader.clone(),
        state: cluster_node_state(node).to_owned(),
        stage: cluster_node_stage(node).map(str::to_owned),
        run_id: node.run_id.clone(),
        pid: node.pid,
        uptime_ms: node.uptime_ms,
        planned_port: node.planned_port.map(std::num::NonZeroU16::get),
        planned_addr: node.planned_addr.clone(),
        routed_addr: node.routed_addr.clone(),
        listening: node.listening,
        port_policy: node.port_policy.map(|policy| policy.to_string()),
        on_stop: node.on_stop.map(|policy| policy.stable_label().to_owned()),
        spawned_by_parent: node.spawned_by_parent,
        origin: node.origin.as_ref().map(ToJson::to_json),
        restarting: node
            .state
            .as_ref()
            .and_then(|state| runtime::json::Restarting::try_from(state).ok()),
        exit: node
            .state
            .as_ref()
            .and_then(State::exit_reason)
            .map(ToJson::to_json),
        flag: node.flag.stable_label().to_owned(),
        drift_detail: node.drift_detail.clone(),
        error: node.error.clone(),
        children: node.children.iter().map(node_to_json).collect(),
    }
}

/// Canonical lowercase state label for a cluster topology graph node.
///
/// Single source of truth reused by JSON/TSV projection and plain Console cluster trees.
pub(crate) fn cluster_node_state(node: &ClusterGraphNode) -> &'static str {
    if node.target_kind == ClusterTargetKind::External {
        "unmanaged"
    } else if node.flag == GraphNodeFlag::Error {
        "error"
    } else if let Some(state) = &node.state {
        state.stable_label()
    } else {
        "no_managed_run"
    }
}

fn cluster_node_stage(node: &ClusterGraphNode) -> Option<&str> {
    node.state
        .as_ref()
        .and_then(State::runtime)
        .map(|rt| rt.stable_label())
        .or(node.stage.as_deref())
}

fn write_single_tsv_row(
    out: &mut impl Write,
    status: &FullStatusOutput,
    cluster: Option<&ClusterStatusOutput>,
    columns: &[StatusColumn],
) -> io::Result<()> {
    let loader = cluster.map_or("", |cluster| cluster.graph.root_loader.as_str());

    let FullStatusOutput::Managed(full) = status else {
        let (target, domain) = match status {
            FullStatusOutput::NoManagedRun { server, domain } => (
                cluster.map_or_else(
                    || server.to_string_lossy(),
                    |c| c.graph.root_path.to_string_lossy(),
                ),
                domain.stable_label(),
            ),
            FullStatusOutput::Managed(_) => unreachable!(),
        };
        let flag = if cluster.is_some() {
            GraphNodeFlag::Offline.stable_label()
        } else {
            ""
        };
        return write_columns_row(out, columns, |col| match col {
            StatusColumn::TargetKind => Cow::Borrowed("managed"),
            StatusColumn::Target => Cow::Borrowed(target.as_ref()),
            StatusColumn::Domain => Cow::Borrowed(domain),
            StatusColumn::Loader => Cow::Borrowed(loader),
            StatusColumn::State => Cow::Borrowed("no_managed_run"),
            StatusColumn::Flag => Cow::Borrowed(flag),
            _ => Cow::Borrowed(""),
        });
    };

    let snapshot = &full.snapshot;
    let target = cluster.map_or_else(
        || snapshot.reference.server.to_string_lossy(),
        |c| c.graph.root_path.to_string_lossy(),
    );
    let domain = snapshot.domain().stable_label();
    let state = snapshot.state.stable_label();
    let stage = snapshot
        .state
        .runtime()
        .map_or("", |rt| rt.stable_label());
    let run_id = snapshot.reference.run_id.as_str();
    let origin = format_origin(&snapshot.origin);
    let detail = state_tsv_detail(&snapshot.state);
    let flag = if cluster.is_some() {
        if matches!(snapshot.state, State::Running { .. }) {
            GraphNodeFlag::Ok.stable_label()
        } else {
            GraphNodeFlag::Offline.stable_label()
        }
    } else {
        ""
    };

    let live = full.live.as_ref();
    let process = live.and_then(|live| live.process.as_ref());
    let pid = process.map(|proc| proc.pid.to_string()).unwrap_or_default();
    let uptime_ms = process
        .map(|proc| proc.uptime_ms.to_string())
        .unwrap_or_default();
    let listeners = live
        .map(|live| live.listeners.to_string())
        .unwrap_or_default();

    let mut planned_port = Cow::Borrowed("");
    let mut port_source = "";
    let mut planned_addr = Cow::Borrowed("");
    let mut listen = Cow::Borrowed("");
    let mut listening = "";
    let mut java_listen = Cow::Borrowed("");
    let mut rcon_endpoint = Cow::Borrowed("");
    let mut rcon_listen = Cow::Borrowed("");

    if let Some(process) = process {
        match &process.endpoints {
            LiveEndpoints::Server {
                game_port,
                rcon_config,
                network,
            } => {
                if let Some(planned) = game_port {
                    planned_port = Cow::Owned(planned.port.to_string());
                    port_source = planned.source.stable_label();
                }
                if let NetworkStatus::Observed {
                    endpoints:
                        ServerObservedEndpoints {
                            game_listen: gl,
                            rcon_listen: rl,
                        },
                    java_listen: jl,
                } = network
                {
                    listen = join_sockets(gl);
                    java_listen = join_sockets(jl);
                    if game_port.is_some() {
                        listening = if gl.is_empty() { "false" } else { "true" };
                    }
                    if let Some(addrs) = rl.as_deref() {
                        rcon_listen = join_sockets(addrs);
                    }
                }
                if let RconEndpointConfig::Configured { host, port, .. } = rcon_config {
                    rcon_endpoint = Cow::Owned(format_endpoint(host, *port));
                }
            }
            LiveEndpoints::Node {
                proxy_port,
                network,
            } => {
                if let Some(planned) = proxy_port {
                    planned_port = Cow::Owned(planned.port.to_string());
                    port_source = planned.source.stable_label();
                    if cluster.is_some() {
                        planned_addr = Cow::Owned(format!(":{}", planned.port));
                    }
                }
                if let NetworkStatus::Observed {
                    endpoints: NodeObservedEndpoints { proxy_listen: pl },
                    java_listen: jl,
                } = network
                {
                    listen = join_sockets(pl);
                    java_listen = join_sockets(jl);
                    if proxy_port.is_some() {
                        listening = if pl.is_empty() { "false" } else { "true" };
                    }
                }
            }
        }
    }

    let rcon_status = process
        .and_then(|_| snapshot.state.rcon_status())
        .map_or("", |status| status.stable_label());

    write_columns_row(out, columns, |col| match col {
        StatusColumn::ParentPath => "",
        StatusColumn::Route => "",
        StatusColumn::TargetKind => "managed",
        StatusColumn::Target => target.as_ref(),
        StatusColumn::Domain => domain,
        StatusColumn::Loader => loader,
        StatusColumn::State => state,
        StatusColumn::Stage => stage,
        StatusColumn::RunId => run_id,
        StatusColumn::Pid => pid.as_ref(),
        StatusColumn::UptimeMs => uptime_ms.as_ref(),
        StatusColumn::PlannedPort => planned_port.as_ref(),
        StatusColumn::PortSource => port_source,
        StatusColumn::PlannedAddr => planned_addr.as_ref(),
        StatusColumn::RoutedAddr => "",
        StatusColumn::Listen => listen.as_ref(),
        StatusColumn::Listening => listening,
        StatusColumn::JavaListen => java_listen.as_ref(),
        StatusColumn::RconEndpoint => rcon_endpoint.as_ref(),
        StatusColumn::RconListen => rcon_listen.as_ref(),
        StatusColumn::RconStatus => rcon_status,
        StatusColumn::Listeners => listeners.as_ref(),
        StatusColumn::PortPolicy => "",
        StatusColumn::OnStop => "",
        StatusColumn::Origin => origin.as_ref(),
        StatusColumn::Flag => flag,
        StatusColumn::Detail => detail.as_ref(),
    })
}

fn write_cluster_children_tsv(
    out: &mut impl Write,
    children: &[ClusterGraphNode],
    columns: &[StatusColumn],
) -> io::Result<()> {
    for node in children {
        let parent_path = node.parent_path.to_string_lossy();
        let target_kind = node.target_kind.stable_label();
        let domain = node.domain.map_or("", |domain| domain.stable_label());
        let state = cluster_node_state(node);
        let stage = cluster_node_stage(node).unwrap_or("");
        let pid = node.pid.map(|pid| pid.to_string()).unwrap_or_default();
        let uptime_ms = node.uptime_ms.map(|ms| ms.to_string()).unwrap_or_default();
        let planned_port = node
            .planned_port
            .map(|port| port.to_string())
            .unwrap_or_default();
        let listening = match node.listening {
            Some(true) => "true",
            Some(false) => "false",
            None => "",
        };
        let port_policy = node
            .port_policy
            .map(|policy| policy.to_string())
            .unwrap_or_default();
        let on_stop = node.on_stop.map_or("", |policy| policy.stable_label());
        let origin = node
            .origin
            .as_ref()
            .map(format_origin)
            .unwrap_or(Cow::Borrowed(""));
        let flag = node.flag.stable_label();
        let detail = cluster_child_tsv_detail(node);

        write_columns_row(out, columns, |col| match col {
            StatusColumn::ParentPath => parent_path.as_ref(),
            StatusColumn::Route => node.route.as_str(),
            StatusColumn::TargetKind => target_kind,
            StatusColumn::Target => node.target.as_str(),
            StatusColumn::Domain => domain,
            StatusColumn::Loader => node.loader.as_deref().unwrap_or(""),
            StatusColumn::State => state,
            StatusColumn::Stage => stage,
            StatusColumn::RunId => node.run_id.as_deref().unwrap_or(""),
            StatusColumn::Pid => pid.as_ref(),
            StatusColumn::UptimeMs => uptime_ms.as_ref(),
            StatusColumn::PlannedPort => planned_port.as_ref(),
            StatusColumn::PortSource => "",
            StatusColumn::PlannedAddr => node.planned_addr.as_deref().unwrap_or(""),
            StatusColumn::RoutedAddr => node.routed_addr.as_deref().unwrap_or(""),
            StatusColumn::Listen => "",
            StatusColumn::Listening => listening,
            StatusColumn::JavaListen => "",
            StatusColumn::RconEndpoint => "",
            StatusColumn::RconListen => "",
            StatusColumn::RconStatus => "",
            StatusColumn::Listeners => "",
            StatusColumn::PortPolicy => port_policy.as_ref(),
            StatusColumn::OnStop => on_stop,
            StatusColumn::Origin => origin.as_ref(),
            StatusColumn::Flag => flag,
            StatusColumn::Detail => detail.as_ref(),
        })?;
        if !node.children.is_empty() {
            write_cluster_children_tsv(out, &node.children, columns)?;
        }
    }
    Ok(())
}

fn join_sockets(addresses: &[SocketAddr]) -> Cow<'static, str> {
    if addresses.is_empty() {
        return Cow::Borrowed("");
    }
    Cow::Owned(
        addresses
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(","),
    )
}

fn state_tsv_detail(state: &State) -> Cow<'static, str> {
    match state {
        State::Running {
            runtime:
                RuntimeState::Server {
                    stage: ServerStage::GeneratingChunks(progress),
                    ..
                },
        }
        | State::Stopping {
            runtime:
                RuntimeState::Server {
                    stage: ServerStage::GeneratingChunks(progress),
                    ..
                },
        } => Cow::Owned(format!("progress={progress}%")),
        State::Running { .. } | State::Stopping { .. } | State::Killing => Cow::Borrowed(""),
        State::Restarting {
            previous_exit,
            rule,
            attempt,
            delay_ms,
            remaining_ms,
        } => Cow::Owned(format!(
            "previous_exit={};rule={rule};attempt={attempt};delay_ms={delay_ms};remaining_ms={remaining_ms}",
            exit_tsv_detail(previous_exit),
        )),
        State::Exited { reason } => exit_tsv_detail(reason),
    }
}

fn cluster_child_tsv_detail(node: &ClusterGraphNode) -> Cow<'_, str> {
    if let Some(error) = node.error.as_deref() {
        Cow::Borrowed(error)
    } else if let Some(drift) = node.drift_detail.as_deref() {
        Cow::Borrowed(drift)
    } else if let Some(state) = &node.state {
        state_tsv_detail(state)
    } else {
        Cow::Borrowed("")
    }
}

fn exit_tsv_detail(reason: &ExitReason) -> Cow<'static, str> {
    match reason {
        ExitReason::Exited => Cow::Borrowed("exited"),
        ExitReason::Crashed {
            code,
            crash_reports,
        } => {
            if crash_reports.is_empty() {
                Cow::Owned(format!("crashed;code={code}"))
            } else {
                let items: Vec<String> = crash_reports
                    .iter()
                    .map(|report| {
                        let kind = match &report.analysis {
                            Ok(analysis) => analysis.report_type.stable_label(),
                            Err(_) => "error",
                        };
                        format!("{kind}:{}", report.path)
                    })
                    .collect();
                Cow::Owned(format!("crashed;code={code};crash_reports={}", items.join(",")))
            }
        }
        ExitReason::KilledByKacco { .. } => {
            Cow::Owned(format!("killed_by_kacco;code={}", reason.shell_code()))
        }
        ExitReason::KilledByUser => Cow::Borrowed("killed_by_user"),
    }
}
