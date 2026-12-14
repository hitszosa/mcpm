//! Console (`Interactive` and `Plain`) presentation and reusable styled blocks for managed
//! Velocity Node status.

use std::io::{self, Write};

use kacco::operations::shim::{
    FullStatusOutput, LiveEndpoints, LiveProcessStatus, NetworkStatus, NodeObservedEndpoints,
    NodeStage, RuntimeState, State,
};
use kacco_rich::Role;

use super::{
    push_process_header, push_remote_suffix, push_restarting_or_exited_header, push_sep,
    write_plain_planned_port, write_plain_process_header, write_plain_restarting_or_exited,
};
use crate::{
    display::{
        console::ConsoleWriter,
        style::{OutputStyle, text},
        styled::{StyledLine, StyledSegment, write_styled_lines},
    },
    output::{
        ConsoleMode, StableLabel, ToConsole,
        shared::{
            managed::status::format_origin,
            workspace::{push_origin_segments, sockets, state_role},
        },
    },
    server::RemoteInfo,
};

/// Renders a Velocity Node status snapshot in Console mode (`Interactive` or `Plain`).
pub(crate) fn write_console(
    out: &mut impl Write,
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
    mode: ConsoleMode,
) -> io::Result<()> {
    match mode {
        ConsoleMode::Interactive => {
            let style = OutputStyle::new();
            let mut output = ConsoleWriter::new(out);
            let lines = styled_lines(status, remote);
            write_styled_lines(&mut output, &style, &lines)
        }
        ConsoleMode::Plain => write_plain(out, status, remote),
    }
}

pub(crate) const fn node_stage_display(stage: NodeStage) -> (&'static str, Role) {
    match stage {
        NodeStage::Starting => ("Starting", Role::Muted),
        NodeStage::Done => ("Done", Role::Normal),
        NodeStage::Stopping => ("Stopping", Role::Normal),
        NodeStage::Exited => ("Exited", Role::Normal),
    }
}

/// Builds semantic styled lines for a Velocity node status block, shared by static Console
/// output, `attach` cards, and dynamic inline TUI rendering.
pub(crate) fn styled_lines(
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> Vec<StyledLine> {
    let mut lines = Vec::new();
    let mut header = vec![StyledSegment::loader("velocity", "Velocity")];
    push_sep(&mut header);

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
                    push_sep(&mut header);
                    header.push(StyledSegment::role(stage_role, stage_label));
                }
                State::Restarting { .. } | State::Exited { .. } => {
                    push_restarting_or_exited_header(&mut header, state);
                }
                State::Running { .. } | State::Stopping { .. } | State::Killing => {}
            }
            &full.snapshot.reference.server
        }
    };
    lines.push(header);

    let mut node_line = vec![
        StyledSegment::role(Role::Muted, "Node:       "),
        StyledSegment::role(Role::Muted, text(&node_path.to_string_lossy())),
    ];
    push_remote_suffix(&mut node_line, remote);
    lines.push(node_line);

    let FullStatusOutput::Managed(full) = status else {
        return lines;
    };
    lines.push(vec![
        StyledSegment::role(Role::Muted, "Run ID:     "),
        StyledSegment::role(Role::Muted, text(&full.snapshot.reference.run_id)),
    ]);

    let mut origin_line = vec![StyledSegment::role(Role::Muted, "Origin:     ")];
    push_origin_segments(&mut origin_line, &full.snapshot.origin);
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

fn write_plain(
    out: &mut impl Write,
    status: &FullStatusOutput,
    remote: Option<&RemoteInfo>,
) -> io::Result<()> {
    let mut output = ConsoleWriter::new(out);
    writeln!(output, "domain: node")?;
    let FullStatusOutput::Managed(full) = status else {
        let node_path = match status {
            FullStatusOutput::NoManagedRun { server, .. } => server,
            FullStatusOutput::Managed(_) => unreachable!(),
        };
        writeln!(output, "state: no_managed_run")?;
        writeln!(output, "node: {}", text(&node_path.to_string_lossy()))?;
        drop(output);
        if let Some(remote) = remote {
            remote.to_console(out, ConsoleMode::Plain)?;
        }
        return Ok(());
    };

    let state = &full.snapshot.state;
    writeln!(output, "state: {}", state.stable_label())?;
    match state {
        State::Running {
            runtime: RuntimeState::Node { stage },
        }
        | State::Stopping {
            runtime: RuntimeState::Node { stage },
        } => writeln!(output, "stage: {}", stage.stable_label())?,
        State::Restarting { .. } | State::Exited { .. } => {
            write_plain_restarting_or_exited(&mut output, state)?;
        }
        State::Running { .. } | State::Stopping { .. } | State::Killing => {}
    }

    writeln!(
        output,
        "node: {}",
        text(&full.snapshot.reference.server.to_string_lossy())
    )?;
    writeln!(output, "run_id: {}", text(&full.snapshot.reference.run_id))?;
    writeln!(output, "origin: {}", text(&format_origin(&full.snapshot.origin)))?;

    if let Some(live) = &full.live {
        if let Some(process) = &live.process {
            write_plain_process(&mut output, process)?;
        }
        writeln!(output, "channel: stdin")?;
        writeln!(output, "listeners: {}", live.listeners)?;
    }

    drop(output);
    if let Some(remote) = remote {
        remote.to_console(out, ConsoleMode::Plain)?;
    }
    Ok(())
}

fn write_plain_process(
    output: &mut ConsoleWriter<'_>,
    process: &LiveProcessStatus,
) -> io::Result<()> {
    write_plain_process_header(output, process)?;
    let LiveEndpoints::Node {
        proxy_port,
        network,
    } = &process.endpoints
    else {
        return Ok(());
    };
    write_plain_planned_port(
        output,
        proxy_port.map(|planned| (planned.port, planned.source.stable_label())),
    )?;
    match network {
        NetworkStatus::Observed {
            endpoints: NodeObservedEndpoints { proxy_listen },
            java_listen,
        } => {
            if proxy_port.is_some() {
                if proxy_listen.is_empty() {
                    writeln!(output, "listen: not_listening")?;
                } else {
                    writeln!(output, "listen: {}", sockets(proxy_listen, ", "))?;
                }
            }
            if !java_listen.is_empty() {
                writeln!(output, "java_listen: {}", sockets(java_listen, ", "))?;
            }
        }
        NetworkStatus::Unavailable => {
            writeln!(output, "listen: unknown")?;
        }
    }
    Ok(())
}

fn push_process_lines(lines: &mut Vec<StyledLine>, process: &LiveProcessStatus) {
    push_process_header(lines, "Process:    ", process);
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
            format!("{} ({})", planned.port, planned.source.stable_label()),
        )),
        None => port_line.push(StyledSegment::role(Role::Muted, "unknown")),
    }
    match network {
        NetworkStatus::Observed { .. } if proxy_port.is_none() => {}
        NetworkStatus::Observed {
            endpoints: NodeObservedEndpoints { proxy_listen },
            ..
        } => {
            push_sep(&mut port_line);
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
            push_sep(&mut port_line);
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
