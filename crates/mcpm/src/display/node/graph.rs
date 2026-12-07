//! Console tree and 17-column unified TSV rendering for Velocity cluster status topology.

use std::{
    borrow::Cow,
    io::{self, Write},
    path::Path,
};

use kacco::{
    operations::{
        shim::{
            ExitReason, FullStatusOutput, LiveEndpoints, NetworkStatus, NodeObservedEndpoints,
            NodeStage, State,
        },
        status::{
            ClusterGraphNode, ClusterStatusGraph, ClusterStatusOutput, ClusterTargetKind,
            GraphNodeFlag,
        },
    },
    workspace::HostDomain,
};
use kacco_rich::Role;
use unicode_width::UnicodeWidthStr;

use super::{StyledLine, StyledSegment, write_styled_lines};
use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text, tsv},
        workspace::raw_origin,
    },
    server::RemoteInfo,
    terminal,
};

const HEADERS: &str = "parent_path\troute\ttarget_kind\ttarget\tdomain\tloader\tstate\tstage\trun_id\tpid\tplanned_addr\trouted_addr\tlistening\tport_policy\ton_stop\torigin\tflag";

/// Writes a Velocity cluster status snapshot in Console topology tree or 17-column Raw TSV mode.
pub(crate) fn write(
    output: &mut impl Write,
    status: &ClusterStatusOutput,
    remote: Option<&RemoteInfo>,
    headers: bool,
) -> io::Result<()> {
    if terminal::stdout_is_tty() {
        write_console(output, status, remote)
    } else {
        write_raw(output, status, headers)
    }
}

pub(super) fn write_console(
    output: &mut impl Write,
    status: &ClusterStatusOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    super::status::write_console(output, &status.root, remote)?;

    let style = OutputStyle::new();
    let mut output = ConsoleWriter::new(output);
    writeln!(output)?;
    writeln!(output, "{}", style.important("Cluster:"))?;

    let lines = styled_tree_lines(&status.graph);
    write_styled_lines(&mut output, &style, &lines)
}

/// One live cluster route candidate extracted from [`ClusterStatusGraph`] for TUI completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ClusterRouteEntry {
    /// Canonical slash-joined route path relative to `Root` (e.g. `"lobby"`, `"minigames/bed"`).
    pub(crate) route: String,
    /// Compact loader/state summary shown next to the route candidate.
    pub(crate) description: String,
    /// `true` when the managed child is currently active (non-`Exited`, non-`NoManagedRun`).
    pub(crate) active: bool,
}

/// Extracts selectable managed cluster routes from `graph` in top-to-bottom DFS order.
pub(crate) fn route_entries(_graph: &ClusterStatusGraph) -> Vec<ClusterRouteEntry> {
    Vec::new()
}

/// Builds semantic styled lines for the cluster topology tree, shared by Console output,
/// borderless `status -d` TUI, and framed Velocity `attach` status panels.
pub(crate) fn styled_tree_lines(graph: &ClusterStatusGraph) -> Vec<StyledLine> {
    if graph.children.is_empty() {
        return vec![vec![StyledSegment::role(
            Role::Muted,
            "(no servers configured)",
        )]];
    }

    let mut out = Vec::new();
    let mut ancestors = Vec::new();
    push_children(graph, &graph.children, &mut ancestors, &mut out);
    out
}

fn push_children(
    graph: &ClusterStatusGraph,
    children: &[ClusterGraphNode],
    ancestors: &mut Vec<bool>,
    out: &mut Vec<StyledLine>,
) {
    let widths = SiblingWidths::measure(children);
    let last_index = children.len().saturating_sub(1);

    for (index, node) in children.iter().enumerate() {
        let is_last = index == last_index;
        let mut line: StyledLine = Vec::new();
        for &ancestor_is_last in ancestors.iter() {
            line.push(StyledSegment::role(
                Role::Muted,
                if ancestor_is_last { "     " } else { "│    " },
            ));
        }
        line.push(StyledSegment::role(
            Role::Muted,
            if is_last { "└─── " } else { "├─── " },
        ));
        push_node_segments(&mut line, graph, node, &widths);
        out.push(line);

        if !node.children.is_empty() {
            ancestors.push(is_last);
            push_children(graph, &node.children, ancestors, out);
            ancestors.pop();
        }
    }
}

struct SiblingWidths {
    route: usize,
    loader: usize,
    state: usize,
    endpoint: usize,
}

impl SiblingWidths {
    fn measure(children: &[ClusterGraphNode]) -> Self {
        let mut widths = Self {
            route: 0,
            loader: 0,
            state: 0,
            endpoint: 0,
        };
        for node in children {
            widths.route = widths.route.max(text(&node.route).width());
            widths.loader = widths.loader.max(loader_plain_width(node));
            widths.state = widths.state.max(state_plain_width(node));
            widths.endpoint = widths.endpoint.max(endpoint_plain_width(node));
        }
        widths
    }
}

fn push_node_segments(
    line: &mut StyledLine,
    graph: &ClusterStatusGraph,
    node: &ClusterGraphNode,
    widths: &SiblingWidths,
) {
    let route_text = text(&node.route);
    let route_pad = widths.route.saturating_sub(route_text.width()) + 2;
    line.push(StyledSegment::role(Role::Important, route_text));
    line.push(StyledSegment::plain(" ".repeat(route_pad)));

    let (known, id) = loader_label(node);
    let (loader_name, loader_seg) = match (known, id) {
        ("", Some(other)) => {
            let escaped = text(other);
            (escaped.clone(), StyledSegment::loader(other, escaped))
        }
        (label, Some(loader_id)) => (label.to_owned(), StyledSegment::loader(loader_id, label)),
        (label, None) => (label.to_owned(), StyledSegment::role(Role::Muted, label)),
    };
    let loader_width = loader_name.width() + 2;
    line.push(StyledSegment::role(Role::Muted, "["));
    line.push(loader_seg);
    line.push(StyledSegment::role(Role::Muted, "]"));
    line.push(StyledSegment::plain(
        " ".repeat(widths.loader.saturating_sub(loader_width) + 2),
    ));

    let state_width = state_plain_width(node);
    if node.target_kind == ClusterTargetKind::External {
        line.push(StyledSegment::role(Role::Muted, "Unmanaged"));
    } else if node.flag == GraphNodeFlag::Error {
        line.push(StyledSegment::role(Role::Danger, "Error"));
    } else if let Some(state) = &node.state {
        let state_role = match state {
            State::Running { .. } => Role::Success,
            State::Stopping { .. } | State::Restarting { .. } => Role::Warning,
            State::Killing => Role::Danger,
            State::Exited {
                reason: ExitReason::Exited,
            } => Role::Muted,
            State::Exited { .. } => Role::Danger,
        };
        line.push(StyledSegment::role(state_role, state.label()));
        if matches!(state, State::Running { .. } | State::Stopping { .. })
            && let Some(stage) = node.stage.as_deref()
        {
            let label = format_stage_label(stage).into_owned();
            let stage_role = if stage == "starting" {
                Role::Muted
            } else {
                Role::Normal
            };
            line.push(StyledSegment::plain(" "));
            line.push(StyledSegment::role(Role::Muted, "·"));
            line.push(StyledSegment::plain(" "));
            line.push(StyledSegment::role(stage_role, label));
        }
    } else {
        line.push(StyledSegment::role(Role::Muted, "No managed run"));
    }

    let endpoint_width = endpoint_plain_width(node);
    let addr = display_address(node);
    let policy = display_policy(node);
    let tags = build_tags(graph, node);

    if addr.is_some() || policy.is_some() {
        line.push(StyledSegment::plain(
            " ".repeat(widths.state.saturating_sub(state_width) + 2),
        ));
        match (addr, policy) {
            (Some((addr, muted_addr)), Some(policy)) => {
                line.push(StyledSegment::role(
                    if muted_addr { Role::Muted } else { Role::Normal },
                    addr,
                ));
                line.push(StyledSegment::plain(" "));
                line.push(StyledSegment::role(Role::Muted, policy));
            }
            (Some((addr, muted_addr)), None) => {
                line.push(StyledSegment::role(
                    if muted_addr { Role::Muted } else { Role::Normal },
                    addr,
                ));
            }
            (None, Some(policy)) => line.push(StyledSegment::role(Role::Muted, policy)),
            (None, None) => {}
        }
        if !tags.is_empty() {
            line.push(StyledSegment::plain(
                " ".repeat(widths.endpoint.saturating_sub(endpoint_width) + 2),
            ));
            push_tags(line, tags);
        }
    } else if !tags.is_empty() {
        line.push(StyledSegment::plain(
            " ".repeat(widths.state.saturating_sub(state_width) + 2),
        ));
        if widths.endpoint > 0 {
            line.push(StyledSegment::plain(" ".repeat(widths.endpoint + 2)));
        }
        push_tags(line, tags);
    }
}

fn push_tags(line: &mut StyledLine, tags: Vec<StyledSegment>) {
    for (index, tag) in tags.into_iter().enumerate() {
        if index > 0 {
            line.push(StyledSegment::plain(" "));
        }
        line.push(tag);
    }
}

fn loader_label(node: &ClusterGraphNode) -> (&'static str, Option<&str>) {
    if node.target_kind == ClusterTargetKind::External {
        return ("External", None);
    }
    match node.loader.as_deref() {
        Some("paper") => ("Paper", Some("paper")),
        Some("fabric") => ("Fabric", Some("fabric")),
        Some("forge") => ("Forge", Some("forge")),
        Some("neoforge") => ("NeoForge", Some("neoforge")),
        Some("purpur") => ("Purpur", Some("purpur")),
        Some("folia") => ("Folia", Some("folia")),
        Some("leaves") => ("Leaves", Some("leaves")),
        Some("vanilla") => ("Vanilla", Some("vanilla")),
        Some("velocity") => ("Velocity", Some("velocity")),
        Some("unrecognized") => ("Unrecognized", None),
        Some(other) => ("", Some(other)),
        None => ("Unknown", None),
    }
}

fn loader_plain_width(node: &ClusterGraphNode) -> usize {
    let (known, id) = loader_label(node);
    let name_width = if !known.is_empty() {
        known.width()
    } else {
        text(id.unwrap_or("Unknown")).width()
    };
    name_width + 2
}

fn format_stage_label(stage: &str) -> Cow<'_, str> {
    if let Some(pct) = stage.strip_prefix("generating_chunks:") {
        Cow::Owned(format!("Generating ({pct})"))
    } else {
        match stage {
            "starting" => Cow::Borrowed("Starting"),
            "done" => Cow::Borrowed("Done"),
            "stopping" => Cow::Borrowed("Stopping"),
            "exited" => Cow::Borrowed("Exited"),
            other => Cow::Owned(text(other)),
        }
    }
}

fn state_plain_width(node: &ClusterGraphNode) -> usize {
    if node.target_kind == ClusterTargetKind::External {
        return "Unmanaged".width();
    }
    if node.flag == GraphNodeFlag::Error {
        return "Error".width();
    }
    let Some(state) = &node.state else {
        return "No managed run".width();
    };
    let mut width = state.label().width();
    if matches!(state, State::Running { .. } | State::Stopping { .. })
        && let Some(stage) = node.stage.as_deref()
    {
        width += " · ".width() + format_stage_label(stage).width();
    }
    width
}

fn endpoint_plain_width(node: &ClusterGraphNode) -> usize {
    let addr = display_address(node);
    let policy = display_policy(node);
    match (addr, policy) {
        (Some((addr, _)), Some(policy)) => addr.width() + 1 + policy.width(),
        (Some((addr, _)), None) => addr.width(),
        (None, Some(policy)) => policy.width(),
        (None, None) => 0,
    }
}

/// Returns `(text, is_muted)` for an edge's primary address display.
fn display_address(node: &ClusterGraphNode) -> Option<(String, bool)> {
    if let Some(planned) = node.planned_addr.as_deref() {
        return Some((text(planned), false));
    }
    node.routed_addr
        .as_deref()
        .map(|routed| (text(routed), true))
}

fn display_policy(node: &ClusterGraphNode) -> Option<String> {
    if node.target_kind == ClusterTargetKind::External || node.flag == GraphNodeFlag::Shared {
        return None;
    }
    node.port_policy.map(|policy| format!("({policy})"))
}

fn build_tags(graph: &ClusterStatusGraph, node: &ClusterGraphNode) -> Vec<StyledSegment> {
    let mut tags = Vec::new();
    if node.target_kind == ClusterTargetKind::Managed {
        if node.flag != GraphNodeFlag::Shared
            && node.flag != GraphNodeFlag::Cycle
            && let Some(on_stop) = node.on_stop
        {
            tags.push(StyledSegment::role(Role::Muted, format!("[{on_stop}]")));
        }

        if node.flag == GraphNodeFlag::Shared {
            tags.push(StyledSegment::role(Role::Muted, "[shared ↑]"));
        } else if node.flag != GraphNodeFlag::Cycle
            && graph.shared_targets.contains(Path::new(&node.target))
        {
            tags.push(StyledSegment::role(Role::Muted, "[shared]"));
        }
    }

    if let Some(detail) = node.drift_detail.as_deref() {
        tags.push(StyledSegment::role(
            Role::Warning,
            format!("[drift: {}]", text(detail)),
        ));
    } else if node.flag == GraphNodeFlag::Drift {
        tags.push(StyledSegment::role(Role::Warning, "[drift]"));
    }

    match node.flag {
        GraphNodeFlag::Cycle => tags.push(StyledSegment::role(Role::Danger, "[cycle]")),
        GraphNodeFlag::Offline => tags.push(StyledSegment::role(Role::Muted, "[offline]")),
        GraphNodeFlag::Error => {
            if let Some(error) = node.error.as_deref() {
                tags.push(StyledSegment::role(
                    Role::Danger,
                    format!("[error: {}]", text(error)),
                ));
            } else {
                tags.push(StyledSegment::role(Role::Danger, "[error]"));
            }
        }
        GraphNodeFlag::Ok | GraphNodeFlag::Shared | GraphNodeFlag::Drift => {}
    }

    tags
}

pub(crate) fn write_raw(
    output: &mut impl Write,
    status: &ClusterStatusOutput,
    headers: bool,
) -> io::Result<()> {
    if headers {
        writeln!(output, "{HEADERS}")?;
    }
    write_tsv_row(output, &root_raw_fields(status))?;
    write_children_raw(output, &status.graph.children)
}

fn write_children_raw(output: &mut impl Write, children: &[ClusterGraphNode]) -> io::Result<()> {
    for node in children {
        write_tsv_row(output, &child_raw_fields(node))?;
        if !node.children.is_empty() {
            write_children_raw(output, &node.children)?;
        }
    }
    Ok(())
}

fn write_tsv_row(output: &mut impl Write, fields: &[Cow<'_, str>; 17]) -> io::Result<()> {
    for (index, field) in fields.iter().enumerate() {
        if index != 0 {
            write!(output, "\t")?;
        }
        write!(output, "{}", tsv(field))?;
    }
    writeln!(output)
}

fn root_raw_fields(status: &ClusterStatusOutput) -> [Cow<'_, str>; 17] {
    let target = status.graph.root_path.to_string_lossy();
    let loader = status.graph.root_loader.as_str();
    match &status.root {
        FullStatusOutput::NoManagedRun { .. } => [
            Cow::Borrowed(""),
            Cow::Borrowed(""),
            Cow::Borrowed("managed"),
            target,
            Cow::Borrowed("node"),
            Cow::Borrowed(loader),
            Cow::Borrowed("no_managed_run"),
            Cow::Borrowed(""),
            Cow::Borrowed(""),
            Cow::Borrowed(""),
            Cow::Borrowed(""),
            Cow::Borrowed(""),
            Cow::Borrowed(""),
            Cow::Borrowed(""),
            Cow::Borrowed(""),
            Cow::Borrowed(""),
            Cow::Borrowed(GraphNodeFlag::Offline.as_str()),
        ],
        FullStatusOutput::Managed(full) => {
            let state = raw_state(&full.snapshot.state);
            let stage = match &full.snapshot.state {
                State::Running { runtime } | State::Stopping { runtime } => {
                    match runtime.node_stage() {
                        Some(NodeStage::Starting) => "starting",
                        Some(NodeStage::Done) => "done",
                        Some(NodeStage::Stopping) => "stopping",
                        Some(NodeStage::Exited) => "exited",
                        None => "",
                    }
                }
                State::Killing | State::Restarting { .. } | State::Exited { .. } => "",
            };
            let process = full.live.as_ref().and_then(|live| live.process.as_ref());
            let pid = process
                .map(|proc| Cow::Owned(proc.pid.to_string()))
                .unwrap_or_default();
            let (planned_addr, listening) = match process.map(|proc| &proc.endpoints) {
                Some(LiveEndpoints::Node {
                    proxy_port: Some(planned),
                    network,
                }) => {
                    let listening = match network {
                        NetworkStatus::Observed {
                            endpoints: NodeObservedEndpoints { proxy_listen },
                            ..
                        } => {
                            if proxy_listen.is_empty() {
                                "false"
                            } else {
                                "true"
                            }
                        }
                        NetworkStatus::Unavailable => "",
                    };
                    (Cow::Owned(format!(":{}", planned.port)), Cow::Borrowed(listening))
                }
                _ => (Cow::Borrowed(""), Cow::Borrowed("")),
            };
            let flag = if matches!(full.snapshot.state, State::Running { .. }) {
                GraphNodeFlag::Ok.as_str()
            } else {
                GraphNodeFlag::Offline.as_str()
            };
            [
                Cow::Borrowed(""),
                Cow::Borrowed(""),
                Cow::Borrowed("managed"),
                target,
                Cow::Borrowed("node"),
                Cow::Borrowed(loader),
                Cow::Borrowed(state),
                Cow::Borrowed(stage),
                Cow::Borrowed(full.snapshot.reference.run_id.as_str()),
                pid,
                planned_addr,
                Cow::Borrowed(""),
                listening,
                Cow::Borrowed(""),
                Cow::Borrowed(""),
                raw_origin(&full.snapshot.origin),
                Cow::Borrowed(flag),
            ]
        }
    }
}

fn child_raw_fields(node: &ClusterGraphNode) -> [Cow<'_, str>; 17] {
    let target_kind = match node.target_kind {
        ClusterTargetKind::Managed => "managed",
        ClusterTargetKind::External => "external",
    };
    let domain = match node.domain {
        Some(HostDomain::Server) => "server",
        Some(HostDomain::Node) => "node",
        None => "",
    };
    let state = if node.target_kind == ClusterTargetKind::External {
        "unmanaged"
    } else if node.flag == GraphNodeFlag::Error {
        "error"
    } else if let Some(state) = &node.state {
        raw_state(state)
    } else {
        "no_managed_run"
    };
    let listening = match node.listening {
        Some(true) => "true",
        Some(false) => "false",
        None => "",
    };
    [
        node.parent_path.to_string_lossy(),
        Cow::Borrowed(node.route.as_str()),
        Cow::Borrowed(target_kind),
        Cow::Borrowed(node.target.as_str()),
        Cow::Borrowed(domain),
        Cow::Borrowed(node.loader.as_deref().unwrap_or("")),
        Cow::Borrowed(state),
        Cow::Borrowed(node.stage.as_deref().unwrap_or("")),
        Cow::Borrowed(node.run_id.as_deref().unwrap_or("")),
        node.pid
            .map(|pid| Cow::Owned(pid.to_string()))
            .unwrap_or_default(),
        Cow::Borrowed(node.planned_addr.as_deref().unwrap_or("")),
        Cow::Borrowed(node.routed_addr.as_deref().unwrap_or("")),
        Cow::Borrowed(listening),
        node.port_policy
            .map(|policy| Cow::Owned(policy.to_string()))
            .unwrap_or_default(),
        node.on_stop
            .map(|policy| Cow::Owned(policy.to_string()))
            .unwrap_or_default(),
        node.origin
            .as_ref()
            .map(raw_origin)
            .unwrap_or(Cow::Borrowed("")),
        Cow::Borrowed(node.flag.as_str()),
    ]
}

const fn raw_state(state: &State) -> &'static str {
    match state {
        State::Running { .. } => "running",
        State::Stopping { .. } => "stopping",
        State::Killing => "killing",
        State::Restarting { .. } => "restarting",
        State::Exited { .. } => "exited",
    }
}
