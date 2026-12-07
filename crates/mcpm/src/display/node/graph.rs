//! Console tree and 17-column unified TSV rendering for Velocity cluster status topology.

use std::{
    borrow::Cow,
    io::{self, Write},
    path::Path,
};

use kacco::{
    operations::{
        shim::{
            FullStatusOutput, LiveEndpoints, NetworkStatus, NodeObservedEndpoints, NodeStage, State,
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
    writeln!(output, "{}", style.important("Root:"))?;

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
pub(crate) fn route_entries(graph: &ClusterStatusGraph) -> Vec<ClusterRouteEntry> {
    let mut out = Vec::new();
    let mut path = Vec::new();
    collect_route_entries(&graph.children, &mut path, &mut out);
    out
}

fn collect_route_entries<'a>(
    children: &'a [ClusterGraphNode],
    path: &mut Vec<&'a str>,
    out: &mut Vec<ClusterRouteEntry>,
) {
    for node in children {
        if node.target_kind == ClusterTargetKind::External
            || matches!(
                node.flag,
                GraphNodeFlag::Cycle | GraphNodeFlag::Error | GraphNodeFlag::Shared
            )
        {
            continue;
        }
        path.push(node.route.as_str());
        let description = format!("[{}] {}", loader_display_name(node), state_summary(node));
        let active = matches!(
            node.state,
            Some(
                State::Running { .. }
                    | State::Stopping { .. }
                    | State::Killing
                    | State::Restarting { .. }
            )
        );
        out.push(ClusterRouteEntry {
            route: path.join("/"),
            description,
            active,
        });
        if !node.children.is_empty() {
            collect_route_entries(&node.children, path, out);
        }
        path.pop();
    }
}

/// Builds semantic styled lines for the cluster topology tree, shared by Console output,
/// borderless `status -d` TUI, and framed Velocity `attach` status panels.
pub(crate) fn styled_tree_lines(graph: &ClusterStatusGraph) -> Vec<StyledLine> {
    styled_tree_lines_with_focus(graph, None).0
}

/// Builds semantic styled lines for the cluster topology tree while optionally highlighting the
/// node whose full route path from `Root` matches `active_route`, returning `(lines, active_row)`.
pub(super) fn styled_tree_lines_with_focus(
    graph: &ClusterStatusGraph,
    active_route: Option<&[String]>,
) -> (Vec<StyledLine>, Option<usize>) {
    if graph.children.is_empty() {
        return (
            vec![vec![StyledSegment::role(
                Role::Muted,
                "(no servers configured)",
            )]],
            None,
        );
    }

    let mut out = Vec::new();
    let mut ancestors = Vec::new();
    let mut path = Vec::new();
    let mut active_row = None;
    push_children(
        graph,
        &graph.children,
        active_route,
        &mut ancestors,
        &mut path,
        &mut out,
        &mut active_row,
    );
    (out, active_row)
}

fn push_children<'a>(
    graph: &ClusterStatusGraph,
    children: &'a [ClusterGraphNode],
    active_route: Option<&[String]>,
    ancestors: &mut Vec<bool>,
    path: &mut Vec<&'a str>,
    out: &mut Vec<StyledLine>,
    active_row: &mut Option<usize>,
) {
    let widths = SiblingWidths::measure(children);
    let last_index = children.len().saturating_sub(1);

    for (index, node) in children.iter().enumerate() {
        let is_last = index == last_index;
        path.push(node.route.as_str());
        let is_active = active_row.is_none() && route_matches(path, active_route);
        if is_active {
            *active_row = Some(out.len());
        }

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
        push_node_segments(&mut line, graph, node, &widths, is_active);
        out.push(line);

        if !node.children.is_empty() {
            ancestors.push(is_last);
            push_children(
                graph,
                &node.children,
                active_route,
                ancestors,
                path,
                out,
                active_row,
            );
            ancestors.pop();
        }
        path.pop();
    }
}

fn route_matches(path: &[&str], active_route: Option<&[String]>) -> bool {
    let Some(active) = active_route else {
        return false;
    };
    path.len() == active.len()
        && path
            .iter()
            .zip(active.iter())
            .all(|(segment, expected)| segment.eq_ignore_ascii_case(expected))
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
    is_active: bool,
) {
    let route_text = text(&node.route);
    let route_pad = widths.route.saturating_sub(route_text.width()) + 2;
    let route_role = if is_active {
        Role::Primary
    } else {
        Role::Important
    };
    line.push(StyledSegment::role(route_role, route_text));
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
        line.push(StyledSegment::role(
            crate::display::workspace::state_role(state),
            state.label(),
        ));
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

fn loader_display_name(node: &ClusterGraphNode) -> Cow<'static, str> {
    let (known, id) = loader_label(node);
    if !known.is_empty() {
        Cow::Borrowed(known)
    } else {
        Cow::Owned(text(id.unwrap_or("Unknown")))
    }
}

fn loader_plain_width(node: &ClusterGraphNode) -> usize {
    loader_display_name(node).width() + 2
}

fn state_summary(node: &ClusterGraphNode) -> String {
    let Some(state) = &node.state else {
        return "No managed run".to_owned();
    };
    if matches!(state, State::Running { .. } | State::Stopping { .. })
        && let Some(stage) = node.stage.as_deref()
    {
        format!("{} · {}", state.label(), format_stage_label(stage))
    } else {
        state.label().to_owned()
    }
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

#[cfg(test)]
mod tests {
    use std::{
        collections::{BTreeMap, BTreeSet},
        path::PathBuf,
    };

    use kacco::operations::shim::{ExitReason, NodeStage, RconStatus, RuntimeState, ServerStage};

    use super::*;
    use crate::display::styled::Tone;

    fn managed_node(
        route: &str,
        loader: Option<&str>,
        state: Option<State>,
        stage: Option<&str>,
        flag: GraphNodeFlag,
        children: Vec<ClusterGraphNode>,
    ) -> ClusterGraphNode {
        ClusterGraphNode {
            parent_path: PathBuf::from("/cluster"),
            route: route.to_owned(),
            target_kind: ClusterTargetKind::Managed,
            target: format!("/cluster/{route}"),
            domain: Some(if children.is_empty() {
                HostDomain::Server
            } else {
                HostDomain::Node
            }),
            loader: loader.map(str::to_owned),
            state,
            stage: stage.map(str::to_owned),
            run_id: None,
            pid: None,
            uptime_ms: None,
            planned_port: None,
            planned_addr: None,
            routed_addr: None,
            listening: None,
            port_policy: None,
            on_stop: None,
            spawned_by_parent: false,
            origin: None,
            flag,
            drift_detail: None,
            error: None,
            children,
        }
    }

    #[test]
    fn route_entries_and_focus_highlighting_track_nested_dfs_and_skip_non_selectable_edges() {
        let mut external = managed_node(
            "ext",
            Some("external"),
            None,
            None,
            GraphNodeFlag::Ok,
            Vec::new(),
        );
        external.target_kind = ClusterTargetKind::External;

        let bed = managed_node(
            "bed",
            Some("paper"),
            Some(State::Running {
                runtime: RuntimeState::Server {
                    stage: ServerStage::Done,
                    rcon: RconStatus::Connected,
                },
            }),
            Some("done"),
            GraphNodeFlag::Ok,
            Vec::new(),
        );
        let sky = managed_node(
            "sky",
            Some("fabric"),
            None,
            None,
            GraphNodeFlag::Offline,
            Vec::new(),
        );
        let minigames = managed_node(
            "minigames",
            Some("velocity"),
            Some(State::Exited {
                reason: ExitReason::Exited,
            }),
            None,
            GraphNodeFlag::Offline,
            vec![bed, sky],
        );
        let shared = managed_node(
            "bed-alias",
            Some("paper"),
            Some(State::Running {
                runtime: RuntimeState::Server {
                    stage: ServerStage::Done,
                    rcon: RconStatus::Connected,
                },
            }),
            Some("done"),
            GraphNodeFlag::Shared,
            Vec::new(),
        );
        let cycle = managed_node(
            "loop",
            Some("velocity"),
            Some(State::Running {
                runtime: RuntimeState::Node {
                    stage: NodeStage::Done,
                },
            }),
            Some("done"),
            GraphNodeFlag::Cycle,
            Vec::new(),
        );
        let broken = managed_node(
            "broken",
            None,
            None,
            None,
            GraphNodeFlag::Error,
            Vec::new(),
        );
        let restarting = managed_node(
            "survival",
            Some("purpur"),
            Some(State::Restarting {
                previous_exit: ExitReason::Exited,
                rule: "always".to_owned(),
                attempt: 1,
                delay_ms: 5000,
                remaining_ms: 3000,
            }),
            None,
            GraphNodeFlag::Offline,
            Vec::new(),
        );

        let graph = ClusterStatusGraph {
            root_path: PathBuf::from("/cluster"),
            root_loader: "velocity".to_owned(),
            root_routes: BTreeMap::new(),
            children: vec![external, minigames, shared, cycle, broken, restarting],
            shared_targets: BTreeSet::new(),
        };

        let entries = route_entries(&graph);
        assert_eq!(
            entries,
            vec![
                ClusterRouteEntry {
                    route: "minigames".to_owned(),
                    description: "[Velocity] Exited".to_owned(),
                    active: false,
                },
                ClusterRouteEntry {
                    route: "minigames/bed".to_owned(),
                    description: "[Paper] Running · Done".to_owned(),
                    active: true,
                },
                ClusterRouteEntry {
                    route: "minigames/sky".to_owned(),
                    description: "[Fabric] No managed run".to_owned(),
                    active: false,
                },
                ClusterRouteEntry {
                    route: "survival".to_owned(),
                    description: "[Purpur] Restarting".to_owned(),
                    active: true,
                },
            ]
        );

        // Tree rows: 0=ext, 1=minigames, 2=minigames/bed, 3=minigames/sky, 4=bed-alias, 5=loop, 6=broken, 7=survival.
        let focus = vec!["MINIGAMES".to_owned(), "bed".to_owned()];
        let (lines, active_row) = styled_tree_lines_with_focus(&graph, Some(&focus));
        assert_eq!(active_row, Some(2));
        assert!(
            lines[2]
                .iter()
                .any(|seg| seg.text == "bed" && seg.tone == Tone::Role(Role::Primary))
        );
        assert!(
            lines[1]
                .iter()
                .any(|seg| seg.text == "minigames" && seg.tone == Tone::Role(Role::Important))
        );
    }
}
