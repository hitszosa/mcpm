//! Console and fixed-column TSV presentation of Velocity node status.

use std::{
    borrow::Cow,
    io::{self, Write},
};

use kacco::operations::shim::{
    ExitReason, FullStatusOutput, FullStatusSnapshot, LaunchOrigin, LiveEndpoints,
    LiveProcessStatus, NetworkStatus, NodeObservedEndpoints, NodePortSource, NodeStage,
    PlannedPort, RuntimeState, State,
};
use kacco_rich::Role;

use super::{StyledLine, StyledSegment, write_styled_lines};
use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text, tsv},
        workspace::{exit_label, format_exit, node_port_source, raw_origin, sockets, uptime},
    },
    server::RemoteInfo,
    terminal,
};

const HEADERS: &str = "state\tproxy_status\trun_id\tpid\tuptime_ms\tplanned_port\tport_source\tproxy_listen\tjava_listen\tlisteners\texit_kind\texit_detail\torigin";

/// Writes a Velocity node status snapshot in Console or Raw TSV mode.
pub(crate) fn write(
    output: &mut impl Write,
    status: &FullStatusOutput,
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
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let style = OutputStyle::new();
    let mut output = ConsoleWriter::new(output);
    let lines = styled_lines(status, remote);
    write_styled_lines(&mut output, &style, &lines)
}

pub(super) const fn state_role(state: &State) -> Role {
    match state {
        State::Running { .. } => Role::Success,
        State::Stopping { .. } | State::Restarting { .. } => Role::Warning,
        State::Killing => Role::Danger,
        State::Exited {
            reason: ExitReason::Exited,
        } => Role::Muted,
        State::Exited { .. } => Role::Danger,
    }
}

pub(super) const fn node_stage_display(stage: NodeStage) -> (&'static str, Role) {
    match stage {
        NodeStage::Starting => ("Starting", Role::Muted),
        NodeStage::Done => ("Done", Role::Normal),
        NodeStage::Stopping => ("Stopping", Role::Normal),
        NodeStage::Exited => ("Exited", Role::Normal),
    }
}

/// Builds semantic styled lines for a Velocity node status block, shared by static Console
/// output and dynamic inline TUI rendering.
pub(crate) fn styled_lines(
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> Vec<StyledLine> {
    let mut lines = Vec::new();
    let mut header = vec![
        StyledSegment::loader("velocity", "Velocity"),
        StyledSegment::plain(" "),
        StyledSegment::role(Role::Muted, "·"),
        StyledSegment::plain(" "),
    ];

    let node_path = match status {
        FullStatusOutput::NoManagedRun { server, .. } => {
            header.push(StyledSegment::role(Role::Muted, "No managed run"));
            server
        }
        FullStatusOutput::Managed(full) => {
            let state = &full.snapshot.state;
            header.push(StyledSegment::role(state_role(state), state.label()));
            match state {
                State::Running {
                    runtime: RuntimeState::Node { stage },
                }
                | State::Stopping {
                    runtime: RuntimeState::Node { stage },
                } => {
                    let (stage_label, stage_role) = node_stage_display(*stage);
                    header.push(StyledSegment::plain(" "));
                    header.push(StyledSegment::role(Role::Muted, "·"));
                    header.push(StyledSegment::plain(" "));
                    header.push(StyledSegment::role(stage_role, stage_label));
                }
                State::Running { .. } | State::Stopping { .. } | State::Killing => {}
                State::Restarting {
                    previous_exit,
                    rule,
                    attempt,
                    remaining_ms,
                    ..
                } => {
                    let seconds = *remaining_ms as f64 / 1000.0;
                    let rule = text(rule);
                    header.push(StyledSegment::plain(" "));
                    header.push(StyledSegment::role(Role::Muted, "·"));
                    header.push(StyledSegment::plain(" "));
                    header.push(StyledSegment::role(
                        Role::Important,
                        format!("in {seconds:.1}s (rule: {rule}, attempt #{attempt})"),
                    ));
                    header.push(StyledSegment::plain(" "));
                    header.push(StyledSegment::role(Role::Muted, "·"));
                    header.push(StyledSegment::plain(" "));
                    header.push(StyledSegment::role(
                        Role::Normal,
                        exit_label(previous_exit).to_string(),
                    ));
                }
                State::Exited { reason } => {
                    header.push(StyledSegment::plain(" "));
                    header.push(StyledSegment::role(Role::Muted, "·"));
                    header.push(StyledSegment::plain(" "));
                    header.push(StyledSegment::role(
                        Role::Normal,
                        exit_label(reason).to_string(),
                    ));
                }
            }
            &full.snapshot.reference.server
        }
    };
    lines.push(header);

    let mut node_line = vec![
        StyledSegment::role(Role::Muted, "Node:       "),
        StyledSegment::role(Role::Muted, text(&node_path.to_string_lossy())),
    ];
    if let Some(remote) = remote {
        let destination = remote.destination.as_deref().unwrap_or("remote");
        node_line.push(StyledSegment::plain(" "));
        node_line.push(StyledSegment::role(
            Role::Muted,
            format!("({})", text(destination)),
        ));
    }
    lines.push(node_line);

    let FullStatusOutput::Managed(full) = status else {
        return lines;
    };
    lines.push(vec![
        StyledSegment::role(Role::Muted, "Run ID:     "),
        StyledSegment::role(Role::Muted, text(&full.snapshot.reference.run_id)),
    ]);

    let mut origin_line = vec![StyledSegment::role(Role::Muted, "Origin:     ")];
    match &full.snapshot.origin {
        LaunchOrigin::Direct => origin_line.push(StyledSegment::role(Role::Muted, "direct")),
        LaunchOrigin::Cluster { parent, route, .. } => {
            origin_line.push(StyledSegment::role(Role::Normal, "cluster"));
            origin_line.push(StyledSegment::plain(" "));
            origin_line.push(StyledSegment::role(Role::Muted, "·"));
            origin_line.push(StyledSegment::plain(" "));
            origin_line.push(StyledSegment::role(Role::Normal, text(route)));
            origin_line.push(StyledSegment::plain(" "));
            origin_line.push(StyledSegment::role(
                Role::Muted,
                format!("({})", text(&parent.to_string_lossy())),
            ));
        }
    }
    lines.push(origin_line);

    if let Some(live) = &full.live {
        if let Some(process) = &live.process {
            push_process_lines(&mut lines, process);
        }
        lines.push(vec![
            StyledSegment::role(Role::Muted, "Channel:    "),
            StyledSegment::role(Role::Normal, "stdin"),
        ]);
        lines.push(vec![
            StyledSegment::role(Role::Muted, "Listeners:  "),
            StyledSegment::role(Role::Normal, live.listeners.to_string()),
        ]);
    }
    lines
}

fn push_process_lines(lines: &mut Vec<StyledLine>, process: &LiveProcessStatus) {
    lines.push(vec![
        StyledSegment::role(Role::Muted, "Process:    "),
        StyledSegment::role(Role::Important, format!("PID {}", process.pid)),
        StyledSegment::plain(" "),
        StyledSegment::role(Role::Muted, "·"),
        StyledSegment::plain(" "),
        StyledSegment::role(Role::Normal, format!("up {}", uptime(process.uptime_ms))),
    ]);
    let LiveEndpoints::Node {
        proxy_port,
        network,
    } = &process.endpoints
    else {
        return;
    };

    let mut port_line = vec![StyledSegment::role(Role::Muted, "Proxy port: ")];
    match proxy_port {
        Some(planned) => port_line.push(StyledSegment::role(
            Role::Normal,
            format!("{} ({})", planned.port, node_port_source(planned.source)),
        )),
        None => port_line.push(StyledSegment::role(Role::Muted, "unknown")),
    }
    match network {
        NetworkStatus::Observed { .. } if proxy_port.is_none() => {}
        NetworkStatus::Observed {
            endpoints: NodeObservedEndpoints { proxy_listen },
            ..
        } => {
            port_line.push(StyledSegment::plain(" "));
            port_line.push(StyledSegment::role(Role::Muted, "·"));
            port_line.push(StyledSegment::plain(" "));
            if proxy_listen.is_empty() {
                port_line.push(StyledSegment::role(Role::Warning, "not listening"));
            } else {
                port_line.push(StyledSegment::role(
                    Role::Success,
                    format!("listening {}", sockets(proxy_listen, ", ")),
                ));
            }
        }
        NetworkStatus::Unavailable => {
            port_line.push(StyledSegment::plain(" "));
            port_line.push(StyledSegment::role(Role::Muted, "·"));
            port_line.push(StyledSegment::plain(" "));
            port_line.push(StyledSegment::role(Role::Muted, "listen unknown"));
        }
    }
    lines.push(port_line);

    if let NetworkStatus::Observed { java_listen, .. } = network
        && !java_listen.is_empty()
    {
        lines.push(vec![
            StyledSegment::role(Role::Muted, "Java TCP:   "),
            StyledSegment::role(Role::Normal, sockets(java_listen, ", ").to_string()),
        ]);
    }
}

pub(crate) fn write_raw(
    output: &mut impl Write,
    status: &FullStatusOutput,
    headers: bool,
) -> io::Result<()> {
    if headers {
        writeln!(output, "{HEADERS}")?;
    }
    let fields = match status {
        FullStatusOutput::NoManagedRun { .. } => {
            let mut fields = [const { Cow::Borrowed("") }; 13];
            fields[0] = "no_managed_run".into();
            fields
        }
        FullStatusOutput::Managed(full) => raw_fields(full),
    };
    for (index, field) in fields.iter().enumerate() {
        if index != 0 {
            write!(output, "\t")?;
        }
        write!(output, "{}", tsv(field))?;
    }
    writeln!(output)
}

fn raw_fields(full: &FullStatusSnapshot) -> [Cow<'_, str>; 13] {
    let snapshot = &full.snapshot;
    let (state, proxy_status, exit_kind, exit_detail): (&str, &str, &str, Cow<'_, str>) =
        match &snapshot.state {
            State::Running { runtime } | State::Stopping { runtime } => {
                let state = if matches!(snapshot.state, State::Running { .. }) {
                    "running"
                } else {
                    "stopping"
                };
                let proxy = match runtime.node_stage() {
                    Some(NodeStage::Starting) => "starting",
                    Some(NodeStage::Done) => "done",
                    Some(NodeStage::Stopping) => "stopping",
                    Some(NodeStage::Exited) => "exited",
                    None => "",
                };
                (state, proxy, "", Cow::Borrowed(""))
            }
            State::Killing => ("killing", "", "", Cow::Borrowed("")),
            State::Restarting {
                previous_exit,
                rule,
                attempt,
                delay_ms,
                remaining_ms,
            } => (
                "restarting",
                "",
                raw_exit_kind(previous_exit),
                format!(
                    "previous_exit={};rule={rule};attempt={attempt};delay_ms={delay_ms};remaining_ms={remaining_ms}",
                    format_exit(previous_exit)
                )
                .into(),
            ),
            State::Exited { reason } => (
                "exited",
                "",
                raw_exit_kind(reason),
                format_exit(reason).into(),
            ),
        };
    let live = full.live.as_ref();
    let process = live.and_then(|live| live.process.as_ref());
    let (planned, proxy_listen, java_listen): (
        Option<PlannedPort<NodePortSource>>,
        Cow<'_, str>,
        Cow<'_, str>,
    ) = match process.map(|process| &process.endpoints) {
        Some(LiveEndpoints::Node {
            proxy_port,
            network,
        }) => {
            let (proxy_listen, java_listen) = match network {
                NetworkStatus::Observed {
                    endpoints: NodeObservedEndpoints { proxy_listen },
                    java_listen,
                } => (
                    sockets(proxy_listen, ",").to_string().into(),
                    sockets(java_listen, ",").to_string().into(),
                ),
                NetworkStatus::Unavailable => ("".into(), "".into()),
            };
            (*proxy_port, proxy_listen, java_listen)
        }
        _ => (None, "".into(), "".into()),
    };
    [
        state.into(),
        proxy_status.into(),
        snapshot.reference.run_id.as_str().into(),
        process
            .map(|process| process.pid.to_string().into())
            .unwrap_or_default(),
        process
            .map(|process| process.uptime_ms.to_string().into())
            .unwrap_or_default(),
        planned
            .map(|planned| planned.port.to_string().into())
            .unwrap_or_default(),
        planned
            .map(|planned| node_port_source(planned.source).into())
            .unwrap_or_default(),
        proxy_listen,
        java_listen,
        live.map(|live| live.listeners.to_string().into())
            .unwrap_or_default(),
        exit_kind.into(),
        exit_detail,
        raw_origin(&snapshot.origin),
    ]
}

const fn raw_exit_kind(reason: &ExitReason) -> &'static str {
    match reason {
        ExitReason::Exited => "exit",
        ExitReason::Crashed { .. } => "crash",
        ExitReason::KilledByKacco { .. } => "killed_by_kacco",
        ExitReason::KilledByUser => "killed_by_user",
    }
}
